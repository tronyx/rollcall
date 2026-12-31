//! A stand-in for the connector program: it connects out to Rollcall's tunnel
//! with a connector's key, says what is on its list, and connects to what
//! Rollcall asks for when its list allows it, over plain TCP.

use futures_util::{SinkExt, Stream, StreamExt, stream::SplitStream};
use rollcall::tunnel::frame::{Frame, Hello, ListEntry, Refusal};
use rollcall::tunnel::mux::{BoxIo, Ended, Lists, Mux, greet};
use std::collections::{BTreeSet, HashMap};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{
    self, Message, client::IntoClientRequest, http::StatusCode, http::header::AUTHORIZATION,
};

/// A Bambu Lab printer's FTPS port. Its data connections go to other
/// ports, which the printer picks.
pub(crate) const FTPS: u16 = 990;

pub(crate) type Socket = WebSocketStream<TcpStream>;

/// A port on this machine where nothing listens, for as long as the socket
/// is kept: it is bound and never listens, so a connection to it is refused
/// and no other test can be given the port meanwhile. Keep the socket to
/// the end of the test.
pub(crate) fn closed_port() -> (tokio::net::TcpSocket, u16) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = socket.local_addr().unwrap().port();
    (socket, port)
}

/// What a fake connector may connect to: the printers on its list, each an
/// address with its ports.
#[derive(Clone, Default)]
pub(crate) struct Allow {
    pub(crate) entries: Vec<ListEntry>,
}

impl Allow {
    /// These addresses with these ports, each listed as a Klipper printer.
    pub(crate) fn hosts(hosts: &[(&str, &[u16])]) -> Self {
        let entries = hosts
            .iter()
            .map(|(host, ports)| entry("moonraker", host, ports));
        Self {
            entries: entries.collect(),
        }
    }

    /// Whether `host:port` may be connected to. A listed port of a listed
    /// address always. And for an address listed with the FTPS port, any
    /// port from 1024 up while a connection to its FTPS port is open
    /// (`ftps_open`): the data connections of a file transfer.
    pub(crate) fn permits(&self, host: &str, port: u16, ftps_open: bool) -> bool {
        self.permits_at(host, port, FTPS, ftps_open)
    }

    /// [`Allow::permits`], for printers whose FTPS port is `ftps`: a
    /// simulated one listens where it finds room.
    pub(crate) fn permits_at(&self, host: &str, port: u16, ftps: u16, ftps_open: bool) -> bool {
        self.entries.iter().any(|e| {
            e.host == host
                && (e.ports.contains(&port)
                    || (ftps_open && port >= 1024 && e.ports.contains(&ftps)))
        })
    }
}

/// What a fake connector's own network looks like.
#[derive(Clone)]
pub(crate) struct Network {
    /// The FTPS port of the printers on it.
    pub(crate) ftps: u16,
    /// Names that only this network knows, each with its address here.
    pub(crate) names: HashMap<String, String>,
    /// Ports that are somewhere else here: a simulated printer listens
    /// where it finds room, not on the port Rollcall asks for.
    pub(crate) ports: HashMap<u16, u16>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            ftps: FTPS,
            names: HashMap::new(),
            ports: HashMap::new(),
        }
    }
}

/// One printer on a connector's list.
pub(crate) fn entry(kind: &str, host: &str, ports: &[u16]) -> ListEntry {
    ListEntry {
        kind: kind.into(),
        host: host.into(),
        name: None,
        serial: None,
        model: None,
        ports: ports.to_vec(),
    }
}

/// What the fake connector says it is.
pub(crate) fn hello(version: &str) -> Hello {
    Hello {
        protocol: 1,
        name: "fake Rollcall Connector".into(),
        platform: "test-os".into(),
        version: version.into(),
    }
}

/// The connections open to each address's FTPS port.
type FtpsOpen = Arc<Mutex<HashMap<String, usize>>>;

/// How a tunnel's WebSocket was closed: the code and the text.
type Closed = Arc<Mutex<Option<(u16, String)>>>;

/// A connected fake connector. It runs until it is stopped or dropped.
pub(crate) struct FakeConnector {
    task: tokio::task::JoinHandle<Ended>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    lists: Lists,
    allow: Arc<Mutex<Allow>>,
    closed: Closed,
    asked: Arc<Mutex<Vec<(String, u16)>>>,
    refusing: Arc<Mutex<Option<Refusal>>>,
    streams: Streams,
    wire: Wire,
}

impl FakeConnector {
    /// How many connections to printers the connector has open now. A
    /// connection is closed some time after its stream is: the connector
    /// first passes on what was still to go. Wait for this; don't compare
    /// it with what Rollcall does next.
    pub(crate) fn open(&self) -> usize {
        *self.streams.0.lock().unwrap()
    }

    /// The most streams the tunnel had open at the same time, going by the
    /// frames in the order they crossed it: an `Open` Rollcall sent opens
    /// one, and a `Close` from either end, or the connector's refusal, closes
    /// it. This is what the tunnel's limit on streams counts, and it
    /// doesn't depend on how fast the connector's own tasks run.
    pub(crate) fn most_open(&self) -> usize {
        self.wire.0.lock().unwrap().1
    }

    /// Goes away as a connector whose computer was turned off does: the
    /// connection drops, with no goodbye.
    pub(crate) async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = self.task.await;
    }

    /// Changes the connector's list, and tells Rollcall.
    pub(crate) fn set_list(&self, allow: Allow) {
        self.lists.set(allow.entries.clone());
        *self.allow.lock().unwrap() = allow;
    }

    /// Everything Rollcall asked this connector to connect to, refused or not.
    pub(crate) fn asked(&self) -> Vec<(String, u16)> {
        self.asked.lock().unwrap().clone()
    }

    /// From now on the connector refuses whatever it is asked for with this,
    /// though it is on its list; with none, it goes by its list again.
    pub(crate) fn refuse(&self, with: Option<Refusal>) {
        *self.refusing.lock().unwrap() = with;
    }

    /// Waits until Rollcall has ended the tunnel: how the tunnel ended,
    /// and the close code and text Rollcall sent, if it sent any.
    pub(crate) async fn closed(self) -> (Ended, Option<(u16, String)>) {
        let ended = tokio::time::timeout(Duration::from_secs(10), self.task)
            .await
            .expect("the tunnel was still open after 10 seconds")
            .unwrap();
        let closed = self.closed.lock().unwrap().clone();
        (ended, closed)
    }
}

/// Opens the WebSocket at `url` with `key` as the Bearer key (none: no
/// `Authorization` at all). `Err` has the status Rollcall refused it with.
pub(crate) async fn dial(url: &str, key: Option<&str>) -> Result<Socket, StatusCode> {
    let mut request = url.into_client_request().unwrap();
    if let Some(key) = key {
        request
            .headers_mut()
            .insert(AUTHORIZATION, format!("Bearer {key}").parse().unwrap());
    }
    let uri = request.uri().clone();
    let at = format!("{}:{}", uri.host().unwrap(), uri.port_u16().unwrap());
    let tcp = TcpStream::connect(at).await.unwrap();
    match tokio_tungstenite::client_async(request, tcp).await {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::Error::Http(answer)) => Err(answer.status()),
        Err(e) => panic!("opening {url}: {e}"),
    }
}

/// The streams open in a tunnel, by the frames that crossed it, and the
/// most there were at once.
#[derive(Clone, Default)]
struct Wire(Arc<Mutex<(BTreeSet<u32>, usize)>>);

impl Wire {
    /// Takes note of a frame, in the order it was received or sent.
    fn saw(&self, bytes: &[u8]) {
        let mut wire = self.0.lock().unwrap();
        match Frame::decode(bytes) {
            Ok(Frame::Open { id, .. }) => {
                wire.0.insert(id);
                wire.1 = wire.1.max(wire.0.len());
            }
            Ok(Frame::Close { id } | Frame::Refused { id, .. }) => {
                wire.0.remove(&id);
            }
            _ => {}
        }
    }
}

/// The binary messages of a tunnel's WebSocket, as the mux reads them. It
/// keeps how the socket was closed.
struct Frames {
    socket: SplitStream<Socket>,
    closed: Closed,
    wire: Wire,
}

impl Stream for Frames {
    type Item = Result<Vec<u8>, tungstenite::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            match std::task::ready!(self.socket.poll_next_unpin(cx)) {
                Some(Ok(Message::Binary(bytes))) => {
                    self.wire.saw(&bytes);
                    return Poll::Ready(Some(Ok(bytes.to_vec())));
                }
                Some(Ok(Message::Close(frame))) => {
                    *self.closed.lock().unwrap() =
                        frame.map(|f| (u16::from(f.code), f.reason.to_string()));
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Poll::Ready(Some(Err(e))),
                None => return Poll::Ready(None),
            }
        }
    }
}

/// A TCP connection that counts as open, for its address, until it is
/// dropped.
struct Counted {
    io: TcpStream,
    open: Option<(FtpsOpen, String)>,
    streams: Streams,
}

/// How many connections a fake connector has open now.
#[derive(Clone, Default)]
struct Streams(Arc<Mutex<usize>>);

impl Streams {
    fn opened(&self) {
        *self.0.lock().unwrap() += 1;
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        *self.streams.0.lock().unwrap() -= 1;
        if let Some((open, host)) = self.open.take()
            && let Some(n) = open.lock().unwrap().get_mut(&host)
        {
            *n -= 1;
        }
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// A fake connector connected to the tunnel at `url` with `key`, which
/// connects to what `allow` lists. Panics when Rollcall refuses it.
pub(crate) async fn fake_connector(url: &str, key: &str, allow: Allow) -> FakeConnector {
    fake_connector_as(url, key, allow, hello("0.0.1")).await
}

/// [`fake_connector`], saying `hello` about itself.
pub(crate) async fn fake_connector_as(
    url: &str,
    key: &str,
    allow: Allow,
    hello: Hello,
) -> FakeConnector {
    fake_connector_on(url, key, allow, hello, Network::default()).await
}

/// [`fake_connector_as`], on a network of its own: `network` says where the
/// names it knows are, and which port its printers' FTPS is on.
pub(crate) async fn fake_connector_on(
    url: &str,
    key: &str,
    allow: Allow,
    hello: Hello,
    network: Network,
) -> FakeConnector {
    let socket = match dial(url, Some(key)).await {
        Ok(socket) => socket,
        Err(status) => panic!("the tunnel answered {status}"),
    };
    let closed = Closed::default();
    let (sink, stream) = socket.split();
    let wire = Wire::default();
    let sent = wire.clone();
    let mut sink = sink.with(move |bytes: Vec<u8>| {
        sent.saw(&bytes);
        std::future::ready(Ok::<_, tungstenite::Error>(Message::Binary(bytes.into())))
    });
    let mut stream = Frames {
        socket: stream,
        closed: closed.clone(),
        wire: wire.clone(),
    };
    greet(&mut sink, &mut stream, hello)
        .await
        .expect("Rollcall didn't welcome the Rollcall Connector");

    let allow = Arc::new(Mutex::new(allow));
    let ftps = FtpsOpen::default();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let refusing = Arc::new(Mutex::new(None::<Refusal>));
    let network = Arc::new(network);
    let streams = Streams::default();
    let counted = streams.clone();
    let driver = Mux::connector(sink, stream, {
        let (allow, asked, refusing) = (allow.clone(), asked.clone(), refusing.clone());
        move |host: String, port: u16| {
            let (allow, ftps, network) = (allow.clone(), ftps.clone(), network.clone());
            let streams = counted.clone();
            asked.lock().unwrap().push((host.clone(), port));
            let refusing = refusing.lock().unwrap().clone();
            async move {
                if let Some(refusal) = refusing {
                    return Err(refusal);
                }
                let ftps_open = ftps.lock().unwrap().get(&host).is_some_and(|n| *n > 0);
                let permitted =
                    allow
                        .lock()
                        .unwrap()
                        .permits_at(&host, port, network.ftps, ftps_open);
                if !permitted {
                    return Err(Refusal::not_listed(
                        "This printer isn't on the Rollcall Connector's list.",
                    ));
                }
                // The address is looked up here, on the connector's network.
                let at = network.names.get(&host).unwrap_or(&host);
                let to = network.ports.get(&port).copied().unwrap_or(port);
                let io = TcpStream::connect((at.as_str(), to))
                    .await
                    .map_err(|e| Refusal::unreachable(e.to_string()))?;
                let open = (port == network.ftps).then(|| {
                    *ftps.lock().unwrap().entry(host.clone()).or_default() += 1;
                    (ftps, host)
                });
                streams.opened();
                Ok(Box::new(Counted { io, open, streams }) as BoxIo)
            }
        }
    });
    let lists = driver.lists();
    lists.set(allow.lock().unwrap().entries.clone());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        tokio::select! {
            ended = driver => ended,
            _ = stopped => Ended::Stopped,
        }
    });
    FakeConnector {
        task,
        stop: Some(stop),
        lists,
        allow,
        closed,
        asked,
        refusing,
        streams,
        wire,
    }
}
