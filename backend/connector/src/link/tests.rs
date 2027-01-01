//! The tunnel's client against a pretend Rollcall. The connection is a
//! pipe in memory, so the clock can be a paused one: nothing waits on a
//! real network.

use super::*;
use crate::list::Entry;
use crate::state::tests::Dir;
use rollcall_link::ConnectionKind;
use rollcall_link::tunnel::frame::{Frame, ListEntry, RefusalCode};
use rollcall_link::tunnel::mux::{self, OpenError};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

const KEY: &str = "rch_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER_KEY: &str = "rch_fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const ADDRESS: &str = "https://rollcall.example.com/base";

type Socket = WebSocketStream<DuplexStream>;

/// Gives the pretend Rollcall the other end of each connection the connector
/// makes, with the moment it was made and the address asked for.
struct Pipes(mpsc::UnboundedSender<Call>);

pub(crate) struct Call {
    at: Instant,
    address: Url,
    pub(crate) io: DuplexStream,
}

impl Transport for Pipes {
    fn connect<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxIo>> + Send + 'a>> {
        Box::pin(async move {
            let (near, far) = tokio::io::duplex(256 * 1024);
            let call = Call {
                at: Instant::now(),
                address: url.clone(),
                io: far,
            };
            self.0
                .send(call)
                .map_err(|_| io::Error::other("Rollcall is gone"))?;
            Ok(Box::new(near) as BoxIo)
        })
    }
}

/// A connector running against a pretend Rollcall.
pub(crate) struct Connector {
    _dir: Dir,
    pub(crate) store: Arc<Store>,
    calls: mpsc::UnboundedReceiver<Call>,
    pub(crate) status: watch::Receiver<LinkStatus>,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl Connector {
    /// A connector with `list`, paired or not.
    pub(crate) fn start(paired: bool, list: Vec<Entry>) -> Connector {
        Connector::start_with(paired, list, false)
    }

    /// The same, and whether this machine's own addresses may be listed.
    fn start_with(paired: bool, list: Vec<Entry>, loopback: bool) -> Connector {
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        store
            .update(|state| {
                state.name = "Garage".into();
                state.list = list;
            })
            .unwrap();
        if paired {
            store
                .update(|state| state.address = Some(ADDRESS.into()))
                .unwrap();
            store.set_key(Some(KEY)).unwrap();
        }
        let (calls_in, calls) = mpsc::unbounded_channel();
        let (status_in, status) = watch::channel(LinkStatus::Unpaired);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(hold(
            store.clone(),
            Arc::new(Pipes(calls_in)),
            status_in,
            shutdown.clone(),
            Reach { loopback },
            None,
        ));
        Connector {
            _dir: dir,
            store,
            calls,
            status,
            shutdown,
            task,
        }
    }

    /// The connector's next connection.
    pub(crate) async fn call(&mut self) -> Call {
        self.calls
            .recv()
            .await
            .expect("the Rollcall Connector stopped")
    }

    /// Waits until the connector's status is one that `is` takes.
    async fn until(&mut self, is: impl Fn(&LinkStatus) -> bool) -> LinkStatus {
        self.status
            .wait_for(|status| is(status))
            .await
            .unwrap()
            .clone()
    }

    /// Whether the connector made no connection in the next `time`.
    async fn quiet_for(&mut self, time: Duration) -> bool {
        tokio::time::sleep(time).await;
        self.calls.try_recv().is_err()
    }
}

/// What the connector asked for in its WebSocket request.
#[derive(Debug, Default, Clone)]
struct Asked {
    path: String,
    authorization: Option<String>,
    origin: bool,
}

/// Rollcall's answer to the WebSocket request: yes.
// The size of the error is the WebSocket library's to choose.
#[allow(clippy::result_large_err)]
async fn upgrade(io: DuplexStream) -> (Socket, Asked) {
    let asked = Arc::new(Mutex::new(Asked::default()));
    let noted = asked.clone();
    let socket =
        tokio_tungstenite::accept_hdr_async(io, move |request: &Request, response: Response| {
            let header = |name: &str| {
                request
                    .headers()
                    .get(name)
                    .map(|value| value.to_str().unwrap().to_owned())
            };
            *noted.lock().unwrap() = Asked {
                path: request.uri().path().to_owned(),
                authorization: header("authorization"),
                origin: header("origin").is_some(),
            };
            Ok(response)
        })
        .await
        .unwrap();
    let asked = asked.lock().unwrap().clone();
    (socket, asked)
}

/// What Rollcall answers a key it doesn't know with.
const UNAUTHORIZED: &str = r#"{"error":{"code":"unauthorized","message":"This Rollcall Connector's key isn't one Rollcall knows."}}"#;

/// Rollcall's answer to the WebSocket request: no, with `status` and the
/// header lines in `headers`.
async fn refuse(io: DuplexStream, status: &str, headers: &str) {
    let body = if status.starts_with("401") {
        UNAUTHORIZED
    } else {
        ""
    };
    refuse_with(io, status, headers, body).await;
}

/// The same, with `body` as what the answer holds.
async fn refuse_with(mut io: DuplexStream, status: &str, headers: &str, body: &str) {
    let mut request = Vec::new();
    let mut buf = [0u8; 1024];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let n = io.read(&mut buf).await.unwrap();
        assert!(n > 0, "the request was cut short");
        request.extend_from_slice(&buf[..n]);
    }
    let answer = format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\n\r\n{body}",
        body.len()
    );
    io.write_all(answer.as_bytes()).await.unwrap();
    io.shutdown().await.unwrap();
}

fn split(socket: Socket) -> (Out<DuplexStream>, In<DuplexStream>, Arc<Heard>) {
    let heard = Arc::new(Heard::new());
    let (sink, stream) = socket.split();
    let inn = In {
        stream,
        heard: heard.clone(),
    };
    (Out(sink), inn, heard)
}

/// Rollcall's end of a tunnel that is up.
pub(crate) struct Tunnel {
    mux: Mux,
    hello: Hello,
    asked: Asked,
    /// What the connector's end did to the WebSocket.
    heard: Arc<Heard>,
    lists: watch::Receiver<Vec<ListEntry>>,
    task: JoinHandle<Ended>,
}

impl Tunnel {
    /// Takes the connector's connection all the way to a tunnel.
    pub(crate) async fn accept(io: DuplexStream) -> Tunnel {
        let (socket, asked) = upgrade(io).await;
        let (mut out, mut inn, heard) = split(socket);
        let hello = mux::accept(&mut out, &mut inn).await.unwrap();
        let (mux, driver) = Mux::server(out, inn, hello.clone());
        Tunnel {
            lists: mux.list(),
            mux,
            hello,
            asked,
            heard,
            task: tokio::spawn(driver),
        }
    }

    /// The next list the connector sends.
    pub(crate) async fn list(&mut self) -> Vec<ListEntry> {
        self.lists.changed().await.unwrap();
        self.lists.borrow_and_update().clone()
    }

    /// Rollcall goes away without a word: the connection just ends.
    fn drop_dead(self) {
        self.task.abort();
    }
}

/// Says hello back and then closes the WebSocket with `code`, as Rollcall
/// does to a tunnel it ends.
async fn welcome_then_close(io: DuplexStream, code: u16, reason: &str) {
    let (socket, _) = upgrade(io).await;
    let (mut out, mut inn, _) = split(socket);
    mux::accept(&mut out, &mut inn).await.unwrap();
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: reason.to_owned().into(),
    };
    out.0.send(Message::Close(Some(frame))).await.unwrap();
    // Until the connector's end is gone.
    while inn.next().await.is_some() {}
}

fn entry(kind: ConnectionKind, host: &str, ports: &[u16]) -> Entry {
    Entry {
        id: uuid::Uuid::new_v4(),
        kind,
        host: host.parse().unwrap(),
        ports: ports.to_vec(),
        name: Some("Voron".into()),
        serial: None,
        model: None,
    }
}

fn connected(status: &LinkStatus) -> bool {
    matches!(status, LinkStatus::Connected { .. })
}

fn waiting(status: &LinkStatus) -> bool {
    matches!(status, LinkStatus::Waiting { .. })
}

#[tokio::test(start_paused = true)]
async fn sends_empty_list_on_connect() {
    let mut connector = Connector::start(true, Vec::new());
    let call = connector.call().await;
    assert_eq!(call.address.as_str(), ADDRESS);
    let (socket, asked) = upgrade(call.io).await;
    // Where, and with what: the key in its header, nothing a browser sends.
    assert_eq!(asked.path, "/base/api/connector/tunnel");
    assert_eq!(asked.authorization, Some(format!("Bearer {KEY}")));
    assert!(!asked.origin);

    let (mut out, mut inn, _) = split(socket);
    let hello = mux::accept(&mut out, &mut inn).await.unwrap();
    assert_eq!(
        hello,
        Hello {
            protocol: PROTOCOL,
            name: "Garage".into(),
            platform: crate::platform(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    );
    // The very next frame is the list, though nothing is on it.
    let first = inn.next().await.unwrap().unwrap();
    assert_eq!(
        Frame::decode(&first).unwrap(),
        Frame::List {
            entries: Vec::new()
        }
    );
    assert!(connected(&connector.until(connected).await));

    // A ping is answered without the connector's doing.
    out.0
        .send(Message::Ping(b"rollcall"[..].into()))
        .await
        .unwrap();
    let pong = inn.stream.next().await.unwrap().unwrap();
    assert_eq!(pong, Message::Pong(b"rollcall"[..].into()));
}

#[tokio::test(start_paused = true)]
async fn list_change_is_sent() {
    let first = entry(ConnectionKind::Moonraker, "192.168.1.50", &[7125]);
    let mut connector = Connector::start(true, vec![first.clone()]);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.hello.name, "Garage");
    assert_eq!(tunnel.asked.authorization, Some(format!("Bearer {KEY}")));
    let list = tunnel.list().await;
    assert_eq!(list, list::to_wire(std::slice::from_ref(&first)));
    assert_eq!(list[0].host, "192.168.1.50");
    assert_eq!(list[0].ports, [7125]);

    // One more printer approved in the page.
    let second = entry(ConnectionKind::Bambu, "192.168.1.61", &[8883, 990]);
    connector
        .store
        .update(|state| state.list.push(second.clone()))
        .unwrap();
    let list = tunnel.list().await;
    assert_eq!(list, list::to_wire(&[first.clone(), second.clone()]));

    // A change that isn't to the list sends nothing.
    let mut seen = tunnel.mux.list();
    seen.mark_unchanged();
    connector
        .store
        .update(|state| state.password_hash = Some("$argon2id$".into()))
        .unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!seen.has_changed().unwrap());

    // One taken off: the tunnel starts over (closing what was open to
    // it), and the new one is sent the shorter list.
    connector
        .store
        .update(|state| state.list.retain(|entry| entry.id != first.id))
        .unwrap();
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.list().await, list::to_wire(&[second]));
    assert!(connected(&connector.until(connected).await));
}

#[tokio::test(start_paused = true)]
async fn refuses_unlisted_through_the_tunnel() {
    let listed = entry(ConnectionKind::Moonraker, "192.168.1.50", &[7125]);
    let mut connector = Connector::start(true, vec![listed]);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    tunnel.list().await;
    for (host, port) in [
        ("192.168.1.51", 7125),
        ("192.168.1.50", 80),
        ("rollcall.example.com", 443),
        ("127.0.0.1", 7125),
        ("169.254.169.254", 80),
    ] {
        match tunnel.mux.open(host, port).await {
            Err(OpenError::Refused(refusal)) => {
                assert_eq!(refusal.code, RefusalCode::NotListed, "{host}:{port}");
                assert_eq!(refusal.reason, relay::NOT_LISTED);
            }
            other => panic!("{host}:{port}: {other:?}"),
        }
    }
    // The tunnel is still up after them.
    assert!(!tunnel.mux.is_gone());
    assert!(connected(&connector.status.borrow()));
}

/// A printer on this machine, which only a test's connector may list. The
/// clock runs: the connection to it is a real one.
#[tokio::test]
async fn a_listed_printer_is_relayed_and_an_unlisted_one_is_not() {
    let printer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = printer.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut tcp, _) = printer.accept().await.unwrap();
        let mut said = [0u8; 5];
        tcp.read_exact(&mut said).await.unwrap();
        tcp.write_all(&said).await.unwrap();
        tcp.write_all(b" yourself").await.unwrap();
    });
    let listed = entry(ConnectionKind::Moonraker, "127.0.0.1", &[port]);

    // As the connector really runs, this machine is on no list: it isn't
    // sent, and it is refused.
    let mut connector = Connector::start(true, vec![listed.clone()]);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.list().await, Vec::new());
    match tunnel.mux.open("127.0.0.1", port).await {
        Err(OpenError::Refused(refusal)) => assert_eq!(refusal.code, RefusalCode::NotListed),
        other => panic!("{other:?}"),
    }
    connector.shutdown.cancel();
    connector.task.await.unwrap();

    // With the tests' own rule it is, and bytes pass both ways.
    let mut connector = Connector::start_with(true, vec![listed], true);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    let list = tunnel.list().await;
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].host.as_str(), &list[0].ports[..]),
        ("127.0.0.1", &[port][..])
    );
    let mut stream = tunnel.mux.open("127.0.0.1", port).await.unwrap();
    stream.write_all(b"hello").await.unwrap();
    let mut answer = [0u8; 14];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"hello yourself");
    // Another port there is still not on the list.
    match tunnel
        .mux
        .open("127.0.0.1", port.wrapping_add(1).max(1))
        .await
    {
        Err(OpenError::Refused(refusal)) => assert_eq!(refusal.code, RefusalCode::NotListed),
        other => panic!("{other:?}"),
    }
}

/// A pretend printer on this machine that says back whatever it is sent,
/// on as many connections as it is given: its port.
async fn echo_printer() -> u16 {
    let printer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = printer.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = printer.accept().await {
            tokio::spawn(async move {
                let (mut read, mut write) = tokio::io::split(tcp);
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    port
}

/// Whether `stream` still carries bytes both ways.
async fn echoes(stream: &mut (impl AsyncReadExt + AsyncWriteExt + Unpin)) -> bool {
    if stream.write_all(b"ping").await.is_err() {
        return false;
    }
    let mut back = [0u8; 4];
    matches!(
        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut back)).await,
        Ok(Ok(_))
    ) && &back == b"ping"
}

#[tokio::test]
async fn taking_a_printer_off_the_list_closes_what_is_open_to_it() {
    let (gone_port, kept_port, added_port) = (
        echo_printer().await,
        echo_printer().await,
        echo_printer().await,
    );
    let gone = entry(ConnectionKind::Moonraker, "127.0.0.1", &[gone_port]);
    let kept = entry(ConnectionKind::Moonraker, "127.0.0.1", &[kept_port]);
    // The printers are real sockets, so this runs on the real clock. The
    // connector counts its wait from just before it connects, and a call is
    // noted just after: on a busy machine, two calls can be noted a little
    // closer together than the tries were. So the wait is measured from before
    // the first try.
    let started = Instant::now();
    let mut connector = Connector::start_with(true, vec![gone.clone(), kept.clone()], true);
    let first = connector.call().await;
    let mut tunnel = Tunnel::accept(first.io).await;
    assert_eq!(tunnel.list().await.len(), 2);
    let mut to_gone = tunnel.mux.open("127.0.0.1", gone_port).await.unwrap();
    let mut to_kept = tunnel.mux.open("127.0.0.1", kept_port).await.unwrap();
    assert!(echoes(&mut to_gone).await);
    assert!(echoes(&mut to_kept).await);

    // A printer added: the list is sent, and what is open stays open.
    let added = entry(ConnectionKind::Moonraker, "127.0.0.1", &[added_port]);
    connector
        .store
        .update(|state| state.list.push(added.clone()))
        .unwrap();
    assert_eq!(tunnel.list().await.len(), 3);
    assert!(echoes(&mut to_kept).await);
    assert!(echoes(&mut to_gone).await);

    // One taken off: the tunnel is closed at once, and with it every
    // stream, the one to that printer too.
    connector
        .store
        .update(|state| state.list.retain(|entry| entry.id != gone.id))
        .unwrap();
    let mut rest = Vec::new();
    let closed = tokio::time::timeout(Duration::from_secs(3), to_gone.read_to_end(&mut rest)).await;
    assert!(
        closed.is_ok(),
        "the stream to a printer taken off the list stayed open"
    );
    assert!(!echoes(&mut to_gone).await);

    // The connector connects again, no sooner than the first wait, and what
    // is still listed can be opened again; what was taken off can't.
    let second = tokio::time::timeout(Duration::from_secs(15), connector.call())
        .await
        .expect("connected again");
    assert!(second.at >= started + FIRST_WAIT);
    let mut tunnel = Tunnel::accept(second.io).await;
    assert_eq!(tunnel.list().await.len(), 2);
    let mut again = tunnel.mux.open("127.0.0.1", kept_port).await.unwrap();
    assert!(echoes(&mut again).await);
    match tunnel.mux.open("127.0.0.1", gone_port).await {
        Err(OpenError::Refused(refusal)) => assert_eq!(refusal.code, RefusalCode::NotListed),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn reconnects_after_restart_within_budget() {
    let mut connector = Connector::start(true, Vec::new());
    let mut at = Vec::new();

    // Rollcall goes away three times: twice without a word, once saying
    // it restored a backup.
    for round in 0..3 {
        let call = connector.call().await;
        at.push(call.at);
        if round == 2 {
            welcome_then_close(call.io, 1012, "Rollcall restored a backup. Connect again.").await;
            let status = connector.until(waiting).await;
            let LinkStatus::Waiting { reason, .. } = status else {
                unreachable!()
            };
            assert_eq!(reason, reason::RESTORED);
        } else {
            let mut tunnel = Tunnel::accept(call.io).await;
            tunnel.list().await;
            assert!(connected(&connector.until(connected).await));
            tunnel.drop_dead();
            let status = connector.until(waiting).await;
            let LinkStatus::Waiting { until, reason } = status else {
                unreachable!()
            };
            assert_eq!(reason, reason::LOST);
            assert!(until > SystemTime::now());
        }
    }

    // Then it is back, and says "not yet".
    let call = connector.call().await;
    at.push(call.at);
    refuse(call.io, "429 Too Many Requests", "retry-after: 20\r\n").await;
    let status = connector.until(waiting).await;
    assert!(matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::BUSY));
    let call = connector.call().await;
    at.push(call.at);
    let after_429 = at[4] - at[3];

    // And a longer one than any wait of the connector's own.
    refuse(call.io, "503 Service Unavailable", "Retry-After: 900\r\n").await;
    let status = connector.until(waiting).await;
    assert!(
        matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::NOT_ANSWERING)
    );
    let call = connector.call().await;
    at.push(call.at);
    assert!(at[5] - at[4] >= Duration::from_secs(900));

    // No two tries are closer than 6 seconds, so never more than 10 a
    // minute; each wait is longer than the one before; and what Rollcall
    // said was kept to.
    let gaps: Vec<Duration> = at.windows(2).map(|pair| pair[1] - pair[0]).collect();
    for gap in &gaps {
        assert!(*gap >= FIRST_WAIT, "{gaps:?}");
    }
    assert!(gaps[0] <= FIRST_WAIT.mul_f64(1.2), "{gaps:?}");
    assert!(gaps[1] >= Duration::from_secs(12).mul_f64(0.8), "{gaps:?}");
    assert!(gaps[2] >= Duration::from_secs(24).mul_f64(0.8), "{gaps:?}");
    assert!(after_429 >= Duration::from_secs(20), "{gaps:?}");
    assert!(
        after_429 >= Duration::from_secs(48).mul_f64(0.8),
        "{gaps:?}"
    );

    // Connected again, by itself.
    let mut tunnel = Tunnel::accept(call.io).await;
    tunnel.list().await;
    assert!(connected(&connector.until(connected).await));
}

#[tokio::test(start_paused = true)]
async fn the_wait_starts_over_after_a_tunnel_that_held() {
    let mut connector = Connector::start(true, Vec::new());
    // Many short ones: the wait grows to its longest and stays there.
    let mut last = connector.call().await;
    let mut longest = Duration::ZERO;
    for _ in 0..9 {
        drop(last.io);
        let next = connector.call().await;
        longest = next.at - last.at;
        last = next;
    }
    assert!(longest >= LONGEST_WAIT.mul_f64(0.8), "{longest:?}");
    assert!(
        longest <= LONGEST_WAIT.mul_f64(1.2) + CONNECT_TIMEOUT,
        "{longest:?}"
    );

    // One that works for two minutes, and then Rollcall restarts.
    let (socket, _) = upgrade(last.io).await;
    let (mut out, mut inn, _) = split(socket);
    mux::accept(&mut out, &mut inn).await.unwrap();
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_secs(20)).await;
        out.0.send(Message::Ping(Vec::new().into())).await.unwrap();
    }
    assert!(connected(&connector.status.borrow()));
    let ended = Instant::now();
    let frame = CloseFrame {
        code: CloseCode::Away,
        reason: "Rollcall is stopping. Connect again in a moment.".into(),
    };
    out.0.send(Message::Close(Some(frame))).await.unwrap();
    let next = connector.call().await;
    let gap = next.at - ended;
    assert!(gap >= FIRST_WAIT, "{gap:?}");
    assert!(gap <= FIRST_WAIT.mul_f64(1.2) + CLOSE_TIMEOUT, "{gap:?}");
    assert!(matches!(
        &*connector.status.borrow(),
        LinkStatus::Connecting | LinkStatus::Waiting { .. }
    ));
}

#[tokio::test(start_paused = true)]
async fn closes_with_1000_on_shutdown() {
    let mut connector = Connector::start(true, Vec::new());
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    tunnel.list().await;
    connector.until(connected).await;

    let asked = Instant::now();
    connector.shutdown.cancel();
    assert!(matches!(
        tunnel.task.await.unwrap(),
        Ended::Closed | Ended::Failed(_)
    ));
    let (code, _) = tunnel.heard.closed().expect("no close frame");
    assert_eq!(code, 1000);
    connector.task.await.unwrap();
    // Rollcall gives a connector 2 seconds to close; this took none.
    assert!(asked.elapsed() < CLOSE_TIMEOUT);
    // And nothing is tried after it.
    assert!(connector.calls.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn shutdown_ends_a_wait_and_an_unpaired_connector() {
    let mut connector = Connector::start(true, Vec::new());
    drop(connector.call().await.io);
    connector.until(waiting).await;
    connector.shutdown.cancel();
    connector.task.await.unwrap();

    let connector = Connector::start(false, Vec::new());
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(*connector.status.borrow(), LinkStatus::Unpaired);
    connector.shutdown.cancel();
    connector.task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_removed_connector_stops_and_keeps_its_list() {
    let listed = entry(ConnectionKind::Moonraker, "192.168.1.50", &[7125]);
    let mut connector = Connector::start(true, vec![listed.clone()]);
    // Removed in Rollcall: the tunnel is closed with 1008, and the key is
    // no longer known.
    let call = connector.call().await;
    welcome_then_close(call.io, 1008, rollcall_link::tunnel::REMOVED).await;
    let status = connector.until(waiting).await;
    assert!(matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::REPLACED));
    let call = connector.call().await;
    refuse(call.io, "401 Unauthorized", "").await;
    assert_eq!(
        connector.until(|s| *s == LinkStatus::Removed).await,
        LinkStatus::Removed
    );

    // Nothing more is tried, the list is kept, and so is the key file.
    assert!(connector.quiet_for(Duration::from_secs(24 * 3600)).await);
    assert_eq!(*connector.status.borrow(), LinkStatus::Removed);
    assert_eq!(connector.store.get().list, vec![listed]);
    // Nor for a change that is no new pairing.
    connector
        .store
        .update(|state| state.name = "Workshop".into())
        .unwrap();
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);

    // Paired again: it connects at once, with the new key.
    connector.store.set_key(Some(OTHER_KEY)).unwrap();
    let tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(
        tunnel.asked.authorization,
        Some(format!("Bearer {OTHER_KEY}"))
    );
    assert_eq!(tunnel.hello.name, "Workshop");
    assert!(connected(&connector.until(connected).await));
}

#[tokio::test(start_paused = true)]
async fn a_401_without_a_1008_is_removed_too() {
    let mut connector = Connector::start(true, Vec::new());
    refuse(connector.call().await.io, "401 Unauthorized", "").await;
    connector.until(|s| *s == LinkStatus::Removed).await;
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);
}

/// A sign-in page or a proxy in front of Rollcall says 401 too. That is
/// not Rollcall saying the key is gone: the connector goes on trying.
#[tokio::test(start_paused = true)]
async fn a_401_that_is_not_rollcalls_is_tried_again() {
    let mut connector = Connector::start(true, Vec::new());
    let bodies = [
        "",
        "<html>Sign in</html>",
        r#"{"error":"unauthorized"}"#,
        r#"{"error":{"code":"forbidden","message":"no"}}"#,
    ];
    let mut last = None;
    for body in bodies {
        let call = connector.call().await;
        if let Some(last) = last {
            assert!(call.at - last >= FIRST_WAIT);
        }
        last = Some(call.at);
        refuse_with(call.io, "401 Unauthorized", "", body).await;
        let status = connector.until(waiting).await;
        assert!(
            matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::REFUSED),
            "{body}"
        );
    }
    // Rollcall's own is still the end of it.
    refuse(connector.call().await.io, "401 Unauthorized", "").await;
    connector.until(|s| *s == LinkStatus::Removed).await;
}

/// Rollcall said "removed" as it closed the tunnel, so the 401 that comes
/// next is taken as its own whatever it holds: a proxy in front of
/// Rollcall can put a body of its own on it.
#[tokio::test(start_paused = true)]
async fn a_401_after_rollcall_said_removed_is_removed_whatever_it_holds() {
    for body in ["", "<html>Sign in</html>"] {
        let mut connector = Connector::start(true, Vec::new());
        let call = connector.call().await;
        welcome_then_close(call.io, 1008, rollcall_link::tunnel::REMOVED).await;
        connector.until(waiting).await;
        refuse_with(connector.call().await.io, "401 Unauthorized", "", body).await;
        connector.until(|s| *s == LinkStatus::Removed).await;
        assert!(
            connector.quiet_for(Duration::from_secs(3600)).await,
            "{body}"
        );
    }

    // Closed with 1008 for another reason, such a 401 is still only a
    // refusal: the connector goes on trying.
    let mut connector = Connector::start(true, Vec::new());
    let call = connector.call().await;
    let replaced =
        "This Rollcall Connector connected to Rollcall again, from here or somewhere else.";
    welcome_then_close(call.io, 1008, replaced).await;
    connector.until(waiting).await;
    refuse_with(connector.call().await.io, "401 Unauthorized", "", "").await;
    let refused = |s: &LinkStatus| matches!(s, LinkStatus::Waiting { reason, .. } if reason == reason::REFUSED);
    connector.until(refused).await;

    // An answer from Rollcall that isn't a 401, and the word is gone
    // by: such a 401 after it is only a refusal again.
    let mut connector = Connector::start(true, Vec::new());
    let call = connector.call().await;
    welcome_then_close(call.io, 1008, rollcall_link::tunnel::REMOVED).await;
    connector.until(waiting).await;
    refuse(connector.call().await.io, "429 Too Many Requests", "").await;
    refuse_with(connector.call().await.io, "401 Unauthorized", "", "").await;
    connector.until(refused).await;
}

/// Tries that never reached Rollcall between its "removed" and the 401
/// change nothing: no connection, a proxy answering for a Rollcall that
/// is down, a wait that ran out.
#[tokio::test(start_paused = true)]
async fn removed_is_remembered_across_tries_that_never_reached_rollcall() {
    let mut connector = Connector::start(true, Vec::new());
    let call = connector.call().await;
    welcome_then_close(call.io, 1008, rollcall_link::tunnel::REMOVED).await;
    connector.until(waiting).await;
    // The proxy says Rollcall is down, twice.
    for status in ["502 Bad Gateway", "503 Service Unavailable"] {
        refuse(connector.call().await.io, status, "").await;
    }
    // Something takes the connection and never answers.
    let silent = connector.call().await;
    let next = connector.call().await;
    drop(silent);
    // A change in the page that is no new pairing.
    connector
        .store
        .update(|state| state.name = "Workshop".into())
        .unwrap();
    refuse_with(next.io, "401 Unauthorized", "", "<html>Sign in</html>").await;
    connector.until(|s| *s == LinkStatus::Removed).await;
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);
}

/// Paired again while it waits, the connector has a new key: what Rollcall
/// said of the old one is over.
#[tokio::test(start_paused = true)]
async fn a_new_pairing_ends_what_was_said_of_the_old_key() {
    let mut connector = Connector::start(true, Vec::new());
    let call = connector.call().await;
    welcome_then_close(call.io, 1008, rollcall_link::tunnel::REMOVED).await;
    connector.until(waiting).await;
    connector.store.set_key(Some(OTHER_KEY)).unwrap();
    refuse_with(connector.call().await.io, "401 Unauthorized", "", "").await;
    let refused = |s: &LinkStatus| matches!(s, LinkStatus::Waiting { reason, .. } if reason == reason::REFUSED);
    connector.until(refused).await;
}

#[tokio::test(start_paused = true)]
async fn a_new_name_reconnects_with_it() {
    let mut connector = Connector::start(true, Vec::new());
    let first = connector.call().await;
    let at = first.at;
    let mut tunnel = Tunnel::accept(first.io).await;
    assert_eq!(tunnel.hello.name, "Garage");
    tunnel.list().await;
    connector.until(connected).await;

    // Renamed in the page: Rollcall is told at once, with a new hello,
    // and the connection counts like any other.
    connector
        .store
        .update(|state| state.name = "Workshop".into())
        .unwrap();
    let second = connector.call().await;
    // No sooner than the first wait, and not a minute later because the
    // tunnel went quiet.
    let after = second.at - at;
    assert!(after >= FIRST_WAIT, "{after:?}");
    assert!(after < FIRST_WAIT + Duration::from_secs(2), "{after:?}");
    let tunnel = Tunnel::accept(second.io).await;
    assert_eq!(tunnel.hello.name, "Workshop");

    // A change that isn't the name, the address, the key or the list
    // doesn't reconnect.
    connector
        .store
        .update(|state| state.password_hash = Some("$argon2id$".into()))
        .unwrap();
    assert!(connector.quiet_for(Duration::from_secs(30)).await);
}

#[tokio::test(start_paused = true)]
async fn a_change_in_the_page_doesnt_cut_short_what_rollcall_said_to_wait() {
    let mut connector = Connector::start(true, Vec::new());
    let first = connector.call().await;
    let at = first.at;
    refuse(first.io, "429 Too Many Requests", "Retry-After: 120\r\n").await;
    connector.until(waiting).await;

    // A new name, then a new certificate: neither is a reason to come
    // back before Rollcall said.
    tokio::time::sleep(Duration::from_secs(10)).await;
    connector
        .store
        .update(|state| state.name = "Workshop".into())
        .unwrap();
    tokio::time::sleep(Duration::from_secs(10)).await;
    connector
        .store
        .update(|state| state.trust_pem = Some("-----BEGIN CERTIFICATE-----".into()))
        .unwrap();
    assert!(connector.quiet_for(Duration::from_secs(95)).await);
    let next = connector.call().await;
    let after = next.at - at;
    assert!(after >= Duration::from_secs(120), "{after:?}");
    // Not the rest of a longer backoff either: when Rollcall's wait ends.
    assert!(after < Duration::from_secs(122), "{after:?}");
}

/// A change in the page that could make the next try work is tried
/// without the rest of the wait, but never closer than 6 seconds to the
/// try before it.
#[tokio::test(start_paused = true)]
async fn a_new_certificate_address_or_key_cuts_the_wait_short() {
    let mut connector = Connector::start(true, Vec::new());
    // The wait is at its longest.
    let mut last = connector.call().await;
    for _ in 0..8 {
        drop(last.io);
        last = connector.call().await;
    }
    drop(last.io);
    connector.until(waiting).await;

    // A minute into it, Rollcall's certificate is given in the page.
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(connector.calls.try_recv().is_err());
    let changed = Instant::now();
    connector
        .store
        .update(|state| state.trust_pem = Some("a certificate".into()))
        .unwrap();
    let call = connector.call().await;
    assert_eq!(call.at, changed);

    // Changes that come fast are still tries 6 seconds apart: each one
    // counts toward the 10 a minute Rollcall takes.
    let mut at = vec![call.at];
    drop(call.io);
    connector.until(waiting).await;
    connector
        .store
        .update(|state| state.address = Some("https://other.example.com".into()))
        .unwrap();
    let call = connector.call().await;
    assert_eq!(call.address.as_str(), "https://other.example.com/");
    at.push(call.at);
    drop(call.io);
    connector.until(waiting).await;
    connector.store.set_key(Some(OTHER_KEY)).unwrap();
    let call = connector.call().await;
    at.push(call.at);
    assert_eq!(at[1] - at[0], FIRST_WAIT);
    assert_eq!(at[2] - at[1], FIRST_WAIT);

    // The waits started over with it; and a change to anything else
    // cuts nothing short.
    drop(call.io);
    connector.until(waiting).await;
    connector
        .store
        .update(|state| state.name = "Workshop".into())
        .unwrap();
    let call = connector.call().await;
    let gap = call.at - at[2];
    assert!(
        gap >= FIRST_WAIT && gap <= FIRST_WAIT.mul_f64(1.2),
        "{gap:?}"
    );

    // While the tunnel is up, a new certificate changes nothing.
    let mut tunnel = Tunnel::accept(call.io).await;
    tunnel.list().await;
    connector
        .store
        .update(|state| state.trust_pem = None)
        .unwrap();
    assert!(connector.quiet_for(Duration::from_secs(10)).await);
    assert!(!tunnel.mux.is_gone());
}

#[test]
fn retry_after_is_seconds_or_a_date() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let wait = |value: &str| pair::retry_after(value, now);
    assert_eq!(wait("20"), Some(Duration::from_secs(20)));
    assert_eq!(wait(" 0 "), Some(Duration::ZERO));
    // 2027-01-15 08:00:00 UTC is the moment above.
    assert_eq!(
        wait("Fri, 15 Jan 2027 08:01:30 GMT"),
        Some(Duration::from_secs(90))
    );
    // A date that is past is no wait.
    assert_eq!(wait("Fri, 15 Jan 2027 07:00:00 GMT"), Some(Duration::ZERO));
    for nonsense in ["", "soon", "-5", "1.5", "15 Jan"] {
        assert_eq!(wait(nonsense), None, "{nonsense}");
    }
    // Through the header, with the longest that is kept to.
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("86400"));
    assert_eq!(retry_after(&headers), Some(LONGEST_RETRY_AFTER));
    assert_eq!(retry_after(&HeaderMap::new()), None);
}

#[tokio::test(start_paused = true)]
async fn an_address_that_is_no_address_is_not_used() {
    // Put in the state file by hand: a name and password, a query.
    for address in [
        "https://user:secret@rollcall.example.com",
        "https://rollcall.example.com/?token=1",
        "rollcall.example.com",
        "ftp://rollcall.example.com",
    ] {
        let mut connector = Connector::start(true, Vec::new());
        connector.call().await;
        connector
            .store
            .update(|state| state.address = Some(address.into()))
            .unwrap();
        connector.until(|s| *s == LinkStatus::Unpaired).await;
        assert!(
            connector.quiet_for(Duration::from_secs(3600)).await,
            "{address}"
        );
    }
    // As typed in the page, it is used as the page would keep it.
    let mut connector = Connector::start(false, Vec::new());
    connector
        .store
        .update(|state| state.address = Some(" HTTPS://Rollcall.Example.com/base/ ".into()))
        .unwrap();
    connector.store.set_key(Some(KEY)).unwrap();
    let call = connector.call().await;
    assert_eq!(call.address.as_str(), ADDRESS);
}

#[tokio::test(start_paused = true)]
async fn a_connector_that_is_too_old_stops() {
    let mut connector = Connector::start(true, Vec::new());
    // Rollcall reads the hello, says nothing, and closes with 1002.
    let (mut socket, _) = upgrade(connector.call().await.io).await;
    let hello = socket.next().await.unwrap().unwrap();
    assert!(matches!(
        Frame::decode(&hello.into_data()),
        Ok(Frame::Hello(_))
    ));
    let frame = CloseFrame {
        code: CloseCode::Protocol,
        reason: rollcall_link::tunnel::NEEDS_UPDATE.into(),
    };
    socket.close(Some(frame)).await.unwrap();
    connector.until(|s| *s == LinkStatus::NeedsUpdate).await;
    assert!(connector.quiet_for(Duration::from_secs(24 * 3600)).await);

    // A Rollcall that welcomes with another version is the same.
    let mut connector = Connector::start(true, Vec::new());
    let (mut socket, _) = upgrade(connector.call().await.io).await;
    socket.next().await.unwrap().unwrap();
    let welcome = Frame::Welcome {
        protocol: PROTOCOL + 1,
    }
    .encode();
    socket.send(Message::Binary(welcome.into())).await.unwrap();
    connector.until(|s| *s == LinkStatus::NeedsUpdate).await;
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);

    // Another 1002 is only a lost connection.
    let mut connector = Connector::start(true, Vec::new());
    let (mut socket, _) = upgrade(connector.call().await.io).await;
    let frame = CloseFrame {
        code: CloseCode::Protocol,
        reason: "The Rollcall Connector didn't say hello.".into(),
    };
    socket.close(Some(frame)).await.unwrap();
    connector.until(waiting).await;
    connector.call().await;
}

#[tokio::test(start_paused = true)]
async fn an_unpaired_connector_waits_for_a_key() {
    let mut connector = Connector::start(false, Vec::new());
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);
    assert_eq!(*connector.status.borrow(), LinkStatus::Unpaired);
    // An address alone isn't enough, nor is a key that isn't one.
    connector
        .store
        .update(|state| state.address = Some(ADDRESS.into()))
        .unwrap();
    connector.store.set_key(Some("rch_nothing")).unwrap();
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);
    assert_eq!(*connector.status.borrow(), LinkStatus::Unpaired);

    connector.store.set_key(Some(KEY)).unwrap();
    let tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.asked.authorization, Some(format!("Bearer {KEY}")));
    connector.until(connected).await;

    // Unpaired in the page: the tunnel is closed properly and nothing
    // more is tried.
    connector.store.set_key(None).unwrap();
    assert!(matches!(
        tunnel.task.await.unwrap(),
        Ended::Closed | Ended::Failed(_)
    ));
    assert_eq!(tunnel.heard.closed().map(|(code, _)| code), Some(1000));
    connector.until(|s| *s == LinkStatus::Unpaired).await;
    assert!(connector.quiet_for(Duration::from_secs(3600)).await);
}

#[tokio::test(start_paused = true)]
async fn silence_ends_the_tunnel() {
    let mut connector = Connector::start(true, Vec::new());
    let start = Instant::now();
    let (socket, _) = upgrade(connector.call().await.io).await;
    let (mut out, mut inn, heard) = split(socket);
    mux::accept(&mut out, &mut inn).await.unwrap();
    inn.next().await.unwrap().unwrap();
    connector.until(connected).await;

    // With a ping every 20 seconds, as Rollcall sends them, it stays.
    for _ in 0..9 {
        tokio::time::sleep(Duration::from_secs(20)).await;
        out.0.send(Message::Ping(Vec::new().into())).await.unwrap();
    }
    assert!(connected(&connector.status.borrow()));
    assert!(connector.calls.try_recv().is_err());
    let last = Instant::now();
    assert!(last - start >= Duration::from_secs(180));

    // Then nothing: after 60 seconds the connector lets go, saying so, and
    // tries again.
    let status = connector.until(waiting).await;
    assert!(matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::QUIET));
    let gone = Instant::now() - last;
    assert!(gone >= SILENCE, "{gone:?}");
    assert!(gone <= SILENCE + CLOSE_TIMEOUT, "{gone:?}");
    while inn.next().await.is_some() {}
    assert_eq!(heard.closed().map(|(code, _)| code), Some(1000));
    let again = connector.call().await;
    assert!(again.at - last >= SILENCE + FIRST_WAIT);
}

#[tokio::test(start_paused = true)]
async fn what_is_not_rollcall_is_tried_again_later() {
    let mut connector = Connector::start(true, Vec::new());
    refuse(connector.call().await.io, "404 Not Found", "").await;
    let status = connector.until(waiting).await;
    assert!(matches!(status, LinkStatus::Waiting { reason, .. } if reason == reason::NOT_ROLLCALL));
    // What a proxy in front of Rollcall says while Rollcall restarts is
    // not that: Rollcall is there, and isn't answering yet.
    for status in [
        "502 Bad Gateway",
        "503 Service Unavailable",
        "504 Gateway Timeout",
    ] {
        let call = connector.call().await;
        refuse(call.io, status, "").await;
        let said = connector.until(waiting).await;
        assert!(
            matches!(said, LinkStatus::Waiting { reason, .. } if reason == reason::NOT_ANSWERING),
            "{status}"
        );
    }
    // Something that takes the connection and never answers.
    let silent = connector.call().await;
    let next = connector.call().await;
    assert!(next.at - silent.at >= UPGRADE_TIMEOUT + FIRST_WAIT);
    drop(silent);
}

#[test]
fn the_waits_double_to_five_minutes() {
    let mut backoff = Backoff::new();
    let mut expected = FIRST_WAIT;
    for _ in 0..12 {
        let wait = backoff.next();
        assert!(wait >= FIRST_WAIT);
        assert!(
            wait >= expected.mul_f64(0.8) && wait <= expected.mul_f64(1.2),
            "{wait:?}"
        );
        expected = (expected * 2).min(LONGEST_WAIT);
    }
    assert_eq!(expected, LONGEST_WAIT);
    backoff.reset();
    assert!(backoff.next() <= FIRST_WAIT.mul_f64(1.2));
    // Chance moves it both ways.
    let waits: Vec<Duration> = (0..200)
        .map(|_| {
            let mut backoff = Backoff { next: LONGEST_WAIT };
            backoff.next()
        })
        .collect();
    assert!(waits.iter().any(|wait| *wait < LONGEST_WAIT));
    assert!(waits.iter().any(|wait| *wait > LONGEST_WAIT));
    // The first wait can't be shorter, so chance only makes it longer,
    // over the whole of 6 to 7.2 seconds: many connectors that lost Rollcall
    // at one moment don't all come back at 6 seconds sharp.
    let firsts: Vec<Duration> = (0..200).map(|_| Backoff::new().next()).collect();
    let sharp = firsts.iter().filter(|wait| **wait == FIRST_WAIT).count();
    assert!(sharp < 5, "{sharp} of 200 at exactly 6 seconds");
    assert!(firsts.iter().all(|wait| *wait <= FIRST_WAIT.mul_f64(1.2)));
    assert!(firsts.iter().any(|wait| *wait < FIRST_WAIT.mul_f64(1.1)));
    assert!(firsts.iter().any(|wait| *wait > FIRST_WAIT.mul_f64(1.1)));
}

#[test]
fn the_tunnel_address_keeps_the_path_and_never_the_key() {
    let target = Target {
        address: pair::normalise("https://Rollcall.Example.com/base/").unwrap(),
        key: KEY.into(),
        trust: None,
        name: "Garage".into(),
    };
    assert_eq!(
        target.tunnel(),
        "wss://rollcall.example.com/base/api/connector/tunnel"
    );
    let target = Target {
        address: pair::normalise("https://rollcall.example.com:8443").unwrap(),
        key: KEY.into(),
        trust: None,
        name: "Garage".into(),
    };
    assert_eq!(
        target.tunnel(),
        "wss://rollcall.example.com:8443/api/connector/tunnel"
    );
    assert!(!format!("{target:?}").contains("0123456789abcdef"));
}

/// The real transports, on this machine's own network: a clock that runs.
mod transports {
    use super::*;
    use crate::trust::tests::{self_signed, server_config};
    use tokio::net::TcpListener;

    fn store_for(address: &str, trust: Option<String>) -> (Dir, Arc<Store>) {
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        store
            .update(|state| {
                state.name = "Garage".into();
                state.address = Some(address.to_owned());
                state.trust_pem = trust;
            })
            .unwrap();
        store.set_key(Some(KEY)).unwrap();
        (dir, store)
    }

    #[tokio::test]
    async fn the_tunnel_runs_over_tls_with_the_connectors_trust() {
        let made =
            self_signed(rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap());
        let acceptor =
            tokio_rustls::TlsAcceptor::from(server_config(&made, &[&rustls::version::TLS13]));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!(
            "https://localhost:{}",
            listener.local_addr().unwrap().port()
        );
        // Rollcall: TLS, the WebSocket, the hello; what it was asked.
        let rollcall = tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let Ok(tls) = acceptor.accept(tcp).await else {
                    continue;
                };
                let socket = tokio_tungstenite::accept_async(tls).await.unwrap();
                let (sink, stream) = socket.split();
                let mut out = Out(sink);
                let mut inn = In {
                    stream,
                    heard: Arc::new(Heard::new()),
                };
                let hello = mux::accept(&mut out, &mut inn).await.unwrap();
                let list = inn.next().await.unwrap().unwrap();
                return (hello, Frame::decode(&list).unwrap(), out, inn);
            }
        });

        // Without the certificate the connector says why and doesn't connect.
        let (_dir, store) = store_for(&address, None);
        let (status_in, mut status) = watch::channel(LinkStatus::Unpaired);
        let shutdown = CancellationToken::new();
        let transport = Arc::new(TlsTransport::new(store.clone()));
        let task = tokio::spawn(run(store.clone(), transport, status_in, shutdown.clone()));
        let waiting = status.wait_for(waiting).await.unwrap().clone();
        assert!(
            matches!(waiting, LinkStatus::Waiting { reason, .. } if reason == reason::CERTIFICATE)
        );
        shutdown.cancel();
        task.await.unwrap();

        // With it, from the next connection on.
        store
            .update(|state| state.trust_pem = Some(made.pem.clone()))
            .unwrap();
        let (status_in, mut status) = watch::channel(LinkStatus::Unpaired);
        let shutdown = CancellationToken::new();
        let transport = Arc::new(TlsTransport::new(store.clone()));
        let task = tokio::spawn(run(store, transport, status_in, shutdown.clone()));
        let (hello, list, _out, _inn) = rollcall.await.unwrap();
        assert_eq!(hello.name, "Garage");
        assert_eq!(
            list,
            Frame::List {
                entries: Vec::new()
            }
        );
        status.wait_for(connected).await.unwrap();
        shutdown.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn the_tls_connector_never_connects_without_https() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (_dir, store) = store_for(&address, None);
        let transport = TlsTransport::new(store.clone());
        let Err(error) = transport.connect(&Url::parse(&address).unwrap()).await else {
            panic!("connected");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        // And so the connector, with an address someone put in its state file
        // by hand, makes no connection at all.
        let (status_in, mut status) = watch::channel(LinkStatus::Unpaired);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(store, Arc::new(transport), status_in, shutdown.clone()));
        let said = status.wait_for(waiting).await.unwrap().clone();
        assert!(matches!(said, LinkStatus::Waiting { reason, .. } if reason == reason::NOT_HTTPS));
        let knocked = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(knocked.is_err());
        shutdown.cancel();
        task.await.unwrap();

        // A certificate that can't be read is said, not passed over.
        let (_dir, store) = store_for("https://localhost:1", Some("not a certificate".into()));
        let transport = TlsTransport::new(store);
        let Err(error) = transport
            .connect(&Url::parse("https://localhost:1").unwrap())
            .await
        else {
            panic!("connected");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn the_plain_connector_is_for_http_in_tests() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/base", listener.local_addr().unwrap());
        let rollcall = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let socket = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let (sink, stream) = socket.split();
            let mut out = Out(sink);
            let mut inn = In {
                stream,
                heard: Arc::new(Heard::new()),
            };
            let hello = mux::accept(&mut out, &mut inn).await.unwrap();
            (hello, out, inn)
        });
        let (_dir, store) = store_for(&address, None);
        let (status_in, mut status) = watch::channel(LinkStatus::Unpaired);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            store,
            Arc::new(PlainTransport),
            status_in,
            shutdown.clone(),
        ));
        let (hello, _out, _inn) = rollcall.await.unwrap();
        assert_eq!(hello.name, "Garage");
        status.wait_for(connected).await.unwrap();
        shutdown.cancel();
        task.await.unwrap();

        let https = Url::parse("https://rollcall.example.com").unwrap();
        assert!(PlainTransport.connect(&https).await.is_err());
    }
}

#[tokio::test]
async fn slices_that_wait_go_before_the_tunnel_opens() {
    use crate::slices::{Slices, tests as slicing};

    let (dir, rollcall) = (Dir::new(), slicing::Rollcall::start().await);
    let store = slicing::paired(&dir, &rollcall.address);
    let slices = Slices::plain_for_tests(store.clone()).unwrap();
    let pc = uuid::Uuid::new_v4();
    slices.add(slicing::slice("Dragon.gcode"), pc).unwrap();
    let (calls_in, mut calls) = mpsc::unbounded_channel();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn(hold(
        store,
        Arc::new(Pipes(calls_in)),
        watch::channel(LinkStatus::Unpaired).0,
        shutdown.clone(),
        Reach::default(),
        Some(slices.clone()),
    ));
    let call = calls.recv().await.unwrap();
    assert_eq!(rollcall.got.lock().unwrap().len(), 1);
    assert_eq!(slices.status().waiting, 0);
    drop(call);
    shutdown.cancel();
    task.await.unwrap();
}
