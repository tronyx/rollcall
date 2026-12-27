//! Connecting to a printer for Rollcall.
//!
//! [`open`] is asked for every connection Rollcall wants. The helper's list
//! decides ([`Gate`]); what it lets through is connected to, with a limit
//! on how long the printer may take to answer and on how long it may leave
//! a write waiting. Every refusal is logged here, on the helper: the
//! address, the port and the code, nothing else.

use crate::list::Gate;
use rollcall_link::tunnel::frame::{Refusal, RefusalCode};
use rollcall_link::tunnel::mux::BoxIo;
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Sleep;

/// How long a printer has to take a connection. Under the 10 seconds
/// Rollcall waits for the helper's answer.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a printer may leave a write waiting before the connection is
/// given up.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// A Bambu Lab printer's FTPS control port.
const FTPS_CONTROL: u16 = 990;

/// What Rollcall is told when the list doesn't have the address and port.
pub const NOT_LISTED: &str = "That address and port aren't on this helper's list.";
/// What Rollcall is told when the printer took too long.
pub const NO_ANSWER: &str = "The printer didn't answer.";
/// What Rollcall is told when the printer wouldn't take the connection.
pub const NO_CONNECTION: &str = "The printer couldn't be reached.";

/// The FTPS control connections (port 990) open in one tunnel, by
/// address. While one is open, the printer at that address may be
/// connected to on the port it picks for a file.
#[derive(Debug, Clone, Default)]
pub struct Controls(Arc<Mutex<HashMap<IpAddr, usize>>>);

impl Controls {
    /// Whether a control connection to `ip` is open now.
    pub fn is_open(&self, ip: IpAddr) -> bool {
        self.lock().get(&ip).is_some_and(|open| *open > 0)
    }

    /// Counts one more for `ip`, until what is returned is dropped.
    fn opened(&self, ip: IpAddr) -> Counted {
        *self.lock().entry(ip).or_insert(0) += 1;
        Counted {
            controls: self.clone(),
            ip,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, usize>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One open control connection: no longer counted once dropped.
#[derive(Debug)]
struct Counted {
    controls: Controls,
    ip: IpAddr,
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut open = self.controls.lock();
        if let Some(count) = open.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

/// Connects to `host:port` for Rollcall, if `gate` allows it, or says why
/// not: code 1 when the list doesn't have it, code 2 when the printer
/// can't be reached.
pub async fn open(
    gate: &Gate,
    controls: &Controls,
    host: &str,
    port: u16,
) -> Result<BoxIo, Refusal> {
    let ip = match gate.allows(host, port, &|ip| controls.is_open(ip)) {
        Ok(ip) => ip,
        Err(code) => {
            // What Rollcall sent, which may be no address at all: shown
            // with anything odd in it escaped.
            tracing::info!(address = ?host, port, code = code.byte(), "refused a connection");
            return Err(Refusal::new(code, NOT_LISTED));
        }
    };
    let tcp = match within(
        CONNECT_TIMEOUT,
        TcpStream::connect(SocketAddr::new(ip, port)),
    )
    .await
    {
        Ok(tcp) => tcp,
        Err(refusal) => {
            tracing::info!(address = %ip, port, code = refusal.code.byte(), "refused a connection");
            return Err(refusal);
        }
    };
    // Small writes go out as they come: a printer's protocol is a
    // conversation. A printer that won't have it is still connected.
    let _ = tcp.set_nodelay(true);
    let counted = (port == FTPS_CONTROL).then(|| controls.opened(ip));
    Ok(Box::new(TimedIo::new(tcp, WRITE_TIMEOUT, counted)))
}

/// What `connect` gives if it does within `limit`, or the refusal for a
/// printer that can't be reached.
async fn within<T>(
    limit: Duration,
    connect: impl Future<Output = io::Result<T>>,
) -> Result<T, Refusal> {
    match tokio::time::timeout(limit, connect).await {
        Ok(Ok(io)) => Ok(io),
        Ok(Err(_)) => Err(Refusal::new(RefusalCode::Unreachable, NO_CONNECTION)),
        Err(_) => Err(Refusal::new(RefusalCode::Unreachable, NO_ANSWER)),
    }
}

/// A connection whose writes fail when the other side leaves one waiting
/// for longer than the limit, so a printer that stopped reading doesn't
/// hold a stream forever. It also holds the count of an FTPS control
/// connection for as long as it lives.
struct TimedIo<T> {
    io: T,
    limit: Duration,
    /// Running while a write, a flush or a shutdown waits.
    waiting: Option<Pin<Box<Sleep>>>,
    _counted: Option<Counted>,
}

impl<T> TimedIo<T> {
    fn new(io: T, limit: Duration, counted: Option<Counted>) -> TimedIo<T> {
        TimedIo {
            io,
            limit,
            waiting: None,
            _counted: counted,
        }
    }

    /// Passes on what a write answered, timing how long it has been
    /// waiting.
    fn timed<R>(
        &mut self,
        cx: &mut Context<'_>,
        answer: Poll<io::Result<R>>,
    ) -> Poll<io::Result<R>> {
        if answer.is_ready() {
            self.waiting = None;
            return answer;
        }
        let limit = self.limit;
        let waiting = self
            .waiting
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        if waiting.as_mut().poll(cx).is_ready() {
            self.waiting = None;
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the printer stopped taking what was sent",
            )));
        }
        Poll::Pending
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for TimedIo<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for TimedIo<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let answer = Pin::new(&mut self.io).poll_write(cx, buf);
        self.timed(cx, answer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let answer = Pin::new(&mut self.io).poll_flush(cx);
        self.timed(cx, answer)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let answer = Pin::new(&mut self.io).poll_shutdown(cx);
        self.timed(cx, answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::Entry;
    use rollcall_link::ConnectionKind;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    fn entry(kind: ConnectionKind, host: &str, ports: &[u16]) -> Entry {
        Entry {
            id: Uuid::new_v4(),
            kind,
            host: host.parse().unwrap(),
            ports: ports.to_vec(),
            name: None,
            serial: None,
            model: None,
        }
    }

    fn refused(answer: Result<BoxIo, Refusal>) -> Refusal {
        match answer {
            Ok(_) => panic!("connected"),
            Err(refusal) => refusal,
        }
    }

    /// A port on this machine that nothing listens on.
    async fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn refuses_unlisted_with_code_1_and_unreachable_with_code_2() {
        let closed = closed_port().await;
        let gate = Gate::new(vec![
            entry(ConnectionKind::Moonraker, "192.168.1.50", &[7125]),
            entry(ConnectionKind::Moonraker, "127.0.0.1", &[closed]),
        ])
        .allow_loopback_for_tests();
        let controls = Controls::default();

        // Not on the list: another address, another port, a name, an
        // address on the internet, and nothing at all.
        for (host, port) in [
            ("192.168.1.51", 7125),
            ("192.168.1.50", 80),
            ("printer.local", 7125),
            ("8.8.8.8", 7125),
            ("", 7125),
            ("127.0.0.1", closed.wrapping_add(1).max(1)),
        ] {
            let refusal = refused(open(&gate, &controls, host, port).await);
            assert_eq!(refusal.code, RefusalCode::NotListed, "{host}:{port}");
            assert_eq!(refusal.code.byte(), 1);
            assert_eq!(refusal.reason, NOT_LISTED);
        }
        // Without the tests' own rule, this machine isn't on any list.
        let strict = Gate::new(vec![entry(
            ConnectionKind::Moonraker,
            "127.0.0.1",
            &[closed],
        )]);
        let refusal = refused(open(&strict, &controls, "127.0.0.1", closed).await);
        assert_eq!(refusal.code, RefusalCode::NotListed);

        // On the list, and nothing there takes the connection.
        let refusal = refused(open(&gate, &controls, "127.0.0.1", closed).await);
        assert_eq!(refusal.code, RefusalCode::Unreachable);
        assert_eq!(refusal.code.byte(), 2);
        assert_eq!(refusal.reason, NO_CONNECTION);
    }

    #[tokio::test(start_paused = true)]
    async fn a_printer_that_does_not_answer_is_given_8_seconds() {
        let start = tokio::time::Instant::now();
        let never = std::future::pending::<io::Result<TcpStream>>();
        let refusal = within(CONNECT_TIMEOUT, never).await.map(drop).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::Unreachable);
        assert_eq!(refusal.reason, "The printer didn't answer.");
        assert_eq!(start.elapsed(), Duration::from_secs(8));
        // Under what Rollcall waits for the answer.
        assert!(CONNECT_TIMEOUT < rollcall_link::tunnel::mux::OPEN_TIMEOUT);
    }

    #[tokio::test]
    async fn a_listed_printer_is_connected_to() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let mut said = [0u8; 4];
            tcp.read_exact(&mut said).await.unwrap();
            tcp.write_all(&said).await.unwrap();
        });
        let gate = Gate::new(vec![entry(ConnectionKind::Moonraker, "127.0.0.1", &[port])])
            .allow_loopback_for_tests();
        let controls = Controls::default();
        let mut io = open(&gate, &controls, "127.0.0.1", port)
            .await
            .map_err(|refusal| refusal.reason)
            .unwrap();
        io.write_all(b"ping").await.unwrap();
        let mut answer = [0u8; 4];
        io.read_exact(&mut answer).await.unwrap();
        assert_eq!(&answer, b"ping");
        // Not a control connection: nothing is counted.
        assert!(!controls.is_open("127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn a_control_connection_counts_until_it_is_dropped() {
        let controls = Controls::default();
        let ip: IpAddr = "192.168.1.9".parse().unwrap();
        let other: IpAddr = "192.168.1.10".parse().unwrap();
        assert!(!controls.is_open(ip));
        let first = controls.opened(ip);
        let second = controls.opened(ip);
        assert!(controls.is_open(ip));
        assert!(!controls.is_open(other));
        drop(first);
        assert!(controls.is_open(ip));
        drop(second);
        assert!(!controls.is_open(ip));
        assert!(controls.lock().is_empty());
        // Each tunnel counts its own.
        let _open = controls.opened(ip);
        assert!(!Controls::default().is_open(ip));
    }

    /// The printer at `host` with port 990 answering, and a file port.
    #[tokio::test]
    async fn a_file_port_is_open_only_beside_a_control_connection() {
        // Port 990 can't be listened on in a test, so the count is made
        // as `open` makes it for a connection to port 990.
        let data = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = data.local_addr().unwrap().port();
        assert!(port >= 1024);
        let gate = Gate::new(vec![entry(
            ConnectionKind::Bambu,
            "127.0.0.1",
            &[8883, 990],
        )])
        .allow_loopback_for_tests();
        let controls = Controls::default();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();

        let refusal = refused(open(&gate, &controls, "127.0.0.1", port).await);
        assert_eq!(refusal.code, RefusalCode::NotListed);

        let control = TimedIo::new(tokio::io::empty(), WRITE_TIMEOUT, Some(controls.opened(ip)));
        assert!(open(&gate, &controls, "127.0.0.1", port).await.is_ok());
        // A control connection in another tunnel opens nothing in this one.
        let elsewhere = Controls::default();
        let refusal = refused(open(&gate, &elsewhere, "127.0.0.1", port).await);
        assert_eq!(refusal.code, RefusalCode::NotListed);

        drop(control);
        let refusal = refused(open(&gate, &controls, "127.0.0.1", port).await);
        assert_eq!(refusal.code, RefusalCode::NotListed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_nobody_takes_fails_after_30_seconds() {
        // The other end holds 16 bytes and reads none of them.
        let (near, mut far) = tokio::io::duplex(16);
        let mut io = TimedIo::new(near, WRITE_TIMEOUT, None);
        let start = tokio::time::Instant::now();
        io.write_all(&[7u8; 16]).await.unwrap();
        assert_eq!(start.elapsed(), Duration::ZERO);
        let error = io.write_all(&[7u8; 16]).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed(), Duration::from_secs(30));

        // A write that is taken in time starts the count again.
        let reader = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let mut taken = [0u8; 16];
            far.read_exact(&mut taken).await.unwrap();
            tokio::time::sleep(Duration::from_secs(20)).await;
            far.read_exact(&mut taken).await.unwrap();
            far
        });
        io.write_all(&[7u8; 16]).await.unwrap();
        io.write_all(&[7u8; 16]).await.unwrap();
        assert_eq!(start.elapsed(), Duration::from_secs(70));
        // Reading never times out.
        let _far = reader.await.unwrap();
        let mut one = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(3600), io.read(&mut one)).await;
        assert!(read.is_err());
    }
}
