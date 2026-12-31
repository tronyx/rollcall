//! Serving the page over TLS, with limits so that slow or many
//! connections can't keep the customer from reaching it:
//!
//! - at most 64 connections open, and at most 8 from one address (an IPv6
//!   one by its /64); past that, a new connection is closed right after it
//!   is taken;
//! - 10 s for the TLS handshake, 30 s for a request's headers;
//! - 30 s for each request, from its headers to its answer, reading the
//!   body included: past it, the answer is a 408 and the connection closes;
//! - a connection closes 60 s after its last answer was handed over, or
//!   after the handshake, when no new request has come. Bytes trickling in
//!   or out don't extend it;
//! - a connection 10 minutes old is closed once the answer it is giving
//!   has been handed over (at once when it is giving none), so one address
//!   can't hold its 8 for good with a request now and then.

use super::{DRAIN, error};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::ConnectInfo,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use http_body::Frame;
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::ServerConfig;
use std::{
    collections::HashMap,
    convert::Infallible,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet, time::Instant};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

/// The server's limits. Tests make the times short.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) handshake: Duration,
    pub(crate) headers: Duration,
    pub(crate) request: Duration,
    pub(crate) idle: Duration,
    /// However busy, a connection is closed after the answer it is giving
    /// once it is this old.
    pub(crate) lifetime: Duration,
    pub(crate) connections: usize,
    pub(crate) per_address: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            handshake: Duration::from_secs(10),
            headers: Duration::from_secs(30),
            request: Duration::from_secs(30),
            idle: Duration::from_secs(60),
            lifetime: Duration::from_secs(10 * 60),
            connections: 64,
            per_address: 8,
        }
    }
}

/// After a request's own time is up, how long its 408 has to be written.
const ANSWER_408: Duration = Duration::from_secs(5);

/// Serves `app` over TLS on `listener` until `shutdown`; then stops taking
/// connections and gives those open up to [`DRAIN`] to finish.
pub async fn serve(
    listener: TcpListener,
    tls: Arc<ServerConfig>,
    app: Router,
    shutdown: CancellationToken,
) {
    serve_with(listener, tls, app, shutdown, Limits::default()).await;
}

/// Serves `app` without TLS on `listener`, which is [`listen_local`]'s, as
/// [`serve`] does. Every connection comes from this computer, so its one
/// address may have all of them. That leaves someone else signed in to it
/// able to use them all up, which keeps the page from opening and no more.
pub async fn serve_local(listener: TcpListener, app: Router, shutdown: CancellationToken) {
    let limits = Limits::default();
    let limits = Limits {
        per_address: limits.connections,
        ..limits
    };
    serve_on(listener, None, app, shutdown, limits).await;
}

pub(crate) async fn serve_with(
    listener: TcpListener,
    tls: Arc<ServerConfig>,
    app: Router,
    shutdown: CancellationToken,
    limits: Limits,
) {
    serve_on(
        listener,
        Some(TlsAcceptor::from(tls)),
        app,
        shutdown,
        limits,
    )
    .await;
}

async fn serve_on(
    listener: TcpListener,
    acceptor: Option<TlsAcceptor>,
    app: Router,
    shutdown: CancellationToken,
    limits: Limits,
) {
    let mut connections = JoinSet::new();
    let open = Arc::new(Semaphore::new(limits.connections));
    let addresses = Addresses::default();
    loop {
        let permit = tokio::select! {
            () = shutdown.cancelled() => break,
            permit = open.clone().acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => break,
            },
        };
        let (tcp, from) = tokio::select! {
            () = shutdown.cancelled() => break,
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(error) => {
                    // Out of file handles, most likely: a moment's rest.
                    tracing::warn!(%error, "the page couldn't take a connection");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        while connections.try_join_next().is_some() {}
        let Some(counted) = addresses.enter(from.ip(), limits.per_address) else {
            tracing::debug!(ip = %from.ip(), "too many connections from one address");
            drop(tcp);
            continue;
        };
        let (acceptor, app, shutdown) = (acceptor.clone(), app.clone(), shutdown.clone());
        connections.spawn(async move {
            // Both held until the connection ends.
            let _permit = permit;
            let _counted = counted;
            let Some(acceptor) = acceptor else {
                return serve_one(tcp, from, app, shutdown, limits).await;
            };
            let Ok(Ok(tls)) = tokio::time::timeout(limits.handshake, acceptor.accept(tcp)).await
            else {
                return;
            };
            serve_one(tls, from, app, shutdown, limits).await;
        });
    }
    drop(listener);
    let drained = tokio::time::timeout(DRAIN, async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        connections.abort_all();
    }
}

/// When a connection is closed if nothing more happens.
#[derive(Clone)]
struct Deadline(Arc<Mutex<Instant>>);

impl Deadline {
    fn new(at: Instant) -> Deadline {
        Deadline(Arc::new(Mutex::new(at)))
    }

    fn set(&self, at: Instant) {
        *lock(&self.0) = at;
    }

    /// Returns once the deadline, as it is then, has passed.
    async fn passed(&self) {
        loop {
            let at = *lock(&self.0);
            if Instant::now() >= at {
                return;
            }
            tokio::time::sleep_until(at).await;
        }
    }
}

async fn serve_one<S>(
    stream: S,
    from: SocketAddr,
    app: Router,
    shutdown: CancellationToken,
    limits: Limits,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let born = Instant::now();
    let deadline = Deadline::new(born + limits.idle);
    let watched = deadline.clone();
    let service =
        hyper::service::service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
            // Where the request came from, for the limit on wrong passwords.
            req.extensions_mut().insert(ConnectInfo(from));
            let (app, deadline) = (app.clone(), deadline.clone());
            // A request under way: its own time, not the idle time.
            deadline.set(Instant::now() + limits.request + ANSWER_408);
            async move {
                let res = match tokio::time::timeout(limits.request, app.oneshot(req)).await {
                    Ok(Ok(res)) => res,
                    Ok(Err(never)) => match never {},
                    Err(_) => {
                        let mut res = error(
                            StatusCode::REQUEST_TIMEOUT,
                            "timeout",
                            "That took too long. Try again.",
                        );
                        res.headers_mut()
                            .insert(header::CONNECTION, HeaderValue::from_static("close"));
                        res
                    }
                };
                Ok::<Response, Infallible>(res.map(|body| {
                    Body::new(Handed {
                        body,
                        deadline,
                        idle: limits.idle,
                    })
                }))
            }
        });
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(limits.headers)
        .serve_connection(TokioIo::new(stream), service);
    tokio::pin!(connection);
    tokio::select! {
        _ = connection.as_mut() => {}
        // Dropping the connection closes it.
        () = watched.passed() => {}
        // Old enough: the answer under way, if any, is finished first.
        () = tokio::time::sleep_until(born + limits.lifetime) => {
            connection.as_mut().graceful_shutdown();
            tokio::select! {
                _ = connection.as_mut() => {}
                () = watched.passed() => {}
            }
        }
        () = shutdown.cancelled() => {
            connection.as_mut().graceful_shutdown();
            tokio::select! {
                _ = connection.as_mut() => {}
                () = watched.passed() => {}
            }
        }
    }
}

/// A response's body that, once it has all been handed to the connection,
/// starts the connection's idle time.
struct Handed {
    body: Body,
    deadline: Deadline,
    idle: Duration,
}

impl http_body::Body for Handed {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let polled = Pin::new(&mut self.body).poll_frame(cx);
        if let Poll::Ready(None) = polled {
            self.deadline.set(Instant::now() + self.idle);
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        let end = self.body.is_end_stream();
        if end {
            self.deadline.set(Instant::now() + self.idle);
        }
        end
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.body.size_hint()
    }
}

/// How many connections each address has open.
#[derive(Clone, Default)]
struct Addresses(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// One connection counted against its address, until it is dropped.
struct Counted {
    addresses: Addresses,
    ip: IpAddr,
}

impl Addresses {
    fn enter(&self, ip: IpAddr, most: usize) -> Option<Counted> {
        let ip = super::auth::bucket(ip);
        let mut open = lock(&self.0);
        let n = open.entry(ip).or_insert(0);
        if *n >= most {
            return None;
        }
        *n += 1;
        Some(Counted {
            addresses: self.clone(),
            ip,
        })
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut open = lock(&self.addresses.0);
        if let Some(n) = open.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The page's socket on `port`, on every address of the machine: one
/// socket for IPv6 and IPv4 together, or IPv4 alone where the machine has
/// no IPv6. A port that is taken is an error either way.
pub fn listen(port: u16) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Socket, Type};
    use std::net::{Ipv4Addr, Ipv6Addr};
    fn bind(domain: Domain, addr: SocketAddr) -> std::io::Result<Socket> {
        let socket = Socket::new(domain, Type::STREAM, None)?;
        if domain == Domain::IPV6 {
            // IPv4 too, through the same socket, whatever the system's
            // default (Windows' is IPv6 only).
            socket.set_only_v6(false)?;
        }
        // What tokio's own bind does on Unix: the port can be taken again
        // at once after a restart.
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&addr.into())?;
        socket.listen(1024)?;
        socket.set_nonblocking(true)?;
        Ok(socket)
    }
    let socket = match bind(Domain::IPV6, (Ipv6Addr::UNSPECIFIED, port).into()) {
        Ok(socket) => socket,
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return Err(error),
        Err(_) => bind(Domain::IPV4, (Ipv4Addr::UNSPECIFIED, port).into())?,
    };
    TcpListener::from_std(socket.into())
}

/// The socket of a page for this computer only: 127.0.0.1, on a port the
/// system picks.
pub async fn listen_local() -> std::io::Result<TcpListener> {
    TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Store;
    use crate::state::tests::Dir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio_rustls::client::TlsStream;

    const SHORT: Duration = Duration::from_millis(400);

    struct Running {
        addr: SocketAddr,
        shutdown: CancellationToken,
        _dirs: (Dir, Dir),
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.shutdown.cancel();
        }
    }

    /// The real server on a loopback port, with `limits`, and a page with
    /// one large file.
    async fn running(limits: Limits) -> Running {
        let dir = Dir::new();
        let ui = Dir::new();
        std::fs::create_dir_all(&ui.0).unwrap();
        std::fs::write(ui.0.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(ui.0.join("big.bin"), vec![7u8; 32 << 20]).unwrap();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let status = tokio::sync::watch::channel(crate::link::LinkStatus::Unpaired).1;
        let api = super::super::Api::new(store.clone(), status);
        let app = super::super::app(super::super::Auth::new(store).unwrap(), api, &ui.0);
        let (tls, _) = super::super::cert::load_or_make(&dir.0).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        tokio::spawn(serve_with(listener, tls, app, shutdown.clone(), limits));
        Running {
            addr,
            shutdown,
            _dirs: (dir, ui),
        }
    }

    async fn connect(addr: SocketAddr) -> std::io::Result<TlsStream<TcpStream>> {
        let tcp = TcpStream::connect(addr).await?;
        let config = rollcall_link::tls::printer_config();
        rollcall_link::tls::wrap(&config, "localhost", tcp).await
    }

    /// Reads until the connection closes or fails: what was read.
    async fn read_all(stream: &mut TlsStream<TcpStream>) -> Vec<u8> {
        let mut got = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return got,
                Ok(n) => got.extend_from_slice(&chunk[..n]),
            }
        }
    }

    #[tokio::test]
    async fn a_slow_body_gets_408_and_the_connection_closes() {
        let server = running(Limits {
            request: SHORT,
            idle: Duration::from_secs(30),
            ..Limits::default()
        })
        .await;
        let mut stream = connect(server.addr).await.unwrap();
        stream
            .write_all(
                b"POST /api/login HTTP/1.1\r\nHost: localhost\r\n\
                  X-Requested-With: rollcall-connector\r\nContent-Type: application/json\r\n\
                  Content-Length: 100\r\n\r\n{",
            )
            .await
            .unwrap();
        let started = std::time::Instant::now();
        // A byte now and then, much faster than the idle time.
        let (mut reader, mut writer) = tokio::io::split(stream);
        let trickle = tokio::spawn(async move {
            for _ in 0..100 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if writer.write_all(b" ").await.is_err() {
                    return;
                }
            }
        });
        let mut got = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), reader.read_to_end(&mut got)).await;
        let took = started.elapsed();
        let answer = String::from_utf8_lossy(&got);
        assert!(answer.starts_with("HTTP/1.1 408"), "{answer}");
        assert!(answer.contains(r#""code":"timeout""#), "{answer}");
        assert!(took < Duration::from_secs(3), "{took:?}");
        trickle.abort();
    }

    #[tokio::test]
    async fn at_most_8_connections_from_one_address() {
        let server = running(Limits::default()).await;
        let mut held = Vec::new();
        for _ in 0..8 {
            held.push(connect(server.addr).await.unwrap());
        }
        // The ninth is closed as soon as it is taken.
        let ninth = tokio::time::timeout(Duration::from_secs(5), connect(server.addr))
            .await
            .unwrap();
        assert!(ninth.is_err());
        // One closes: there is room again.
        drop(held.pop());
        let mut again = None;
        for _ in 0..50 {
            if let Ok(stream) = connect(server.addr).await {
                again = Some(stream);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut stream = again.expect("room for another");
        stream
            .write_all(b"GET /api/session HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let answer = read_all(&mut stream).await;
        assert!(answer.starts_with(b"HTTP/1.1 200"));
    }

    /// One whole answer on a connection kept open, or none when the
    /// connection closed first.
    async fn read_answer(stream: &mut TlsStream<TcpStream>) -> Option<String> {
        let mut got = Vec::new();
        let mut byte = [0u8; 1];
        while !got.ends_with(b"\r\n\r\n") {
            match stream.read(&mut byte).await {
                Ok(1) => got.push(byte[0]),
                _ => return None,
            }
        }
        let head = String::from_utf8_lossy(&got).to_ascii_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |n| n.trim().parse().unwrap());
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).await.ok()?;
        got.extend_from_slice(&body);
        Some(String::from_utf8_lossy(&got).into_owned())
    }

    #[tokio::test]
    async fn a_connection_is_closed_once_it_is_old_enough() {
        let server = running(Limits {
            lifetime: SHORT,
            idle: Duration::from_secs(30),
            ..Limits::default()
        })
        .await;
        let mut stream = connect(server.addr).await.unwrap();
        let started = std::time::Instant::now();
        let mut answers = 0;
        // A request well within the idle time, again and again: past its
        // lifetime the connection is closed after an answer, whole.
        loop {
            assert!(started.elapsed() < Duration::from_secs(5), "{answers}");
            let sent = stream
                .write_all(b"GET /api/session HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .await;
            if sent.is_err() {
                break;
            }
            match read_answer(&mut stream).await {
                Some(answer) => {
                    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
                    assert!(answer.ends_with('}'), "{answer}");
                    answers += 1;
                }
                None => break,
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(started.elapsed() >= SHORT);
        assert!(answers >= 2, "{answers}");
        // A new connection is taken as ever.
        let mut again = connect(server.addr).await.unwrap();
        again
            .write_all(b"GET /api/session HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        assert!(read_answer(&mut again).await.is_some());
    }

    #[tokio::test]
    async fn idle_time_counts_from_the_last_answer() {
        let server = running(Limits {
            idle: SHORT,
            ..Limits::default()
        })
        .await;
        // Kept alive after an answer, then nothing: closed.
        let mut stream = connect(server.addr).await.unwrap();
        stream
            .write_all(b"GET /api/session HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let answer = tokio::time::timeout(Duration::from_secs(5), read_all(&mut stream))
            .await
            .unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200"));
        assert!(started.elapsed() < Duration::from_secs(3));

        // Reading a large file slowly doesn't keep the connection open.
        let mut stream = connect(server.addr).await.unwrap();
        stream
            .write_all(b"GET /big.bin HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let mut total = 0;
        let mut chunk = [0u8; 16 * 1024];
        loop {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => total += n,
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert!(started.elapsed() < Duration::from_secs(10), "{total}");
        }
        assert!(total < 32 << 20, "{total}");
    }

    /// The page answers on IPv4 and, where the machine has it, IPv6, and a
    /// taken port is an error rather than a quiet move to IPv4 alone.
    #[tokio::test]
    async fn listens_on_ipv4_and_ipv6() {
        let listener = listen(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        if listener.local_addr().unwrap().is_ipv6() {
            TcpStream::connect(("::1", port)).await.unwrap();
        }
        let taken = listen(port).unwrap_err();
        assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse, "{taken}");
    }

    #[tokio::test]
    async fn the_local_page_is_plain_and_on_this_computer_only() {
        let listener = listen_local().await.unwrap();
        let at = listener.local_addr().unwrap();
        assert!(at.ip().is_loopback());
        let app = Router::new().fallback(|| async { "here" });
        let shutdown = CancellationToken::new();
        let serving = tokio::spawn(serve_local(listener, app, shutdown.clone()));
        // More at once than another address could have.
        let mut open = Vec::new();
        for _ in 0..Limits::default().per_address + 4 {
            let mut tcp = TcpStream::connect(at).await.unwrap();
            tcp.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
                .await
                .unwrap();
            let mut got = [0u8; 15];
            tcp.read_exact(&mut got).await.unwrap();
            assert_eq!(&got, b"HTTP/1.1 200 OK");
            open.push(tcp);
        }
        shutdown.cancel();
        tokio::time::timeout(DRAIN * 2, serving)
            .await
            .expect("it stops")
            .unwrap();
    }
}
