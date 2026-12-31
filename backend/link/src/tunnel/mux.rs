//! Many byte streams over one channel of messages.
//!
//! The channel is anything that sends and receives whole messages (a
//! WebSocket's binary messages, in practice): a `Sink<Vec<u8>>` and a
//! `Stream<Item = Result<Vec<u8>, E>>`. Each message is one [`Frame`].
//!
//! There are two ends. The **server** end ([`Mux::server`]) opens streams with
//! [`Mux::open`]; only it can. The **connector** end ([`Mux::connector`]) is
//! given a function that connects to an address, and for each stream the server
//! opens it calls that function and relays bytes between the stream and what the
//! function returned, or says why it refused. Each end is run by a [`Driver`], a
//! future that reads and writes the channel until the tunnel is over.
//!
//! ## What keeps one end from hurting the other
//!
//! - **Flow control, per stream.** Each direction of a stream starts with
//!   [`INITIAL_CREDIT`] bytes of credit. A sender never sends more than its
//!   credit, and gets more (a `Window` frame) only as the receiver's reader
//!   takes bytes out. So a receiver never holds more than `INITIAL_CREDIT`
//!   bytes for a stream, and a stream nobody reads stops its own sender and
//!   nothing else. An end that sends past its credit, or grants more than a
//!   window, has broken the protocol and the tunnel ends.
//! - **Nothing waits on the reader of a stream.** The driver never blocks:
//!   bytes for a stream go into that stream's buffer (bounded by the credit),
//!   and reading the channel doesn't wait for the channel to be writable, so
//!   two ends that are both full can't deadlock.
//! - **Bounded sending.** Each stream has at most one frame waiting to be
//!   sent, and streams with something to send take turns. Other frames wait
//!   in one queue with a limit; past it the tunnel ends.
//! - **Bounded counts.** At most [`MAX_STREAMS`] streams are in use at a time
//!   on each end, whatever the other end asks for.
//!
//! A `Close` ends a stream both ways: there is no half-close. Stream ids are
//! chosen by the server, count up from 1 and are never used twice in a tunnel.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::io;
use std::ops::Bound;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use futures_util::{Sink, SinkExt, Stream as Messages, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{oneshot, watch};
use tokio::task::{AbortHandle, JoinSet};

use super::frame::{
    Frame, Hello, INITIAL_CREDIT, ListEntry, MAX_DATA, MAX_STREAMS, PROTOCOL, Refusal, RefusalCode,
    protocol_of, valid_host,
};

/// How long [`Mux::open`] waits for the connector to say the stream is open.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long [`accept`] and [`greet`] wait for the other side's first frame.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The reason a connector gives for refusing a stream past [`MAX_STREAMS`].
pub const TOO_MANY: &str = "This Rollcall Connector has too many connections open.";

/// Connector: how long a stream the server closed is kept for a printer that
/// isn't taking what is left for it.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

/// A reader's taken bytes are granted back once there are this many.
const GRANT_STEP: u32 = INITIAL_CREDIT / 4;
/// The most streams kept at all: those in use, and those that are over for
/// the other end but not yet let go of on this one.
const MAX_SLOTS: usize = 2 * MAX_STREAMS;
/// With this many frames waiting to be sent, no new stream is opened.
const QUEUE_FULL: usize = 256;
/// With this many, the other end isn't reading: the tunnel ends.
const QUEUE_LIMIT: usize = 1024;
/// The most frames read, and the most written, before the driver lets other
/// tasks run.
const BUDGET: usize = 32;

/// What a connector connects a stream to: a TCP connection, in practice.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// What the connector's connect function returns.
pub type BoxIo = Box<dyn Io>;

type Dial = Pin<Box<dyn Future<Output = Result<BoxIo, Refusal>> + Send>>;

/// Why a stream wasn't opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The connector wouldn't, or couldn't, connect: the kind of reason, and
    /// its reason in words.
    Refused(Refusal),
    /// The tunnel is over.
    Gone,
    /// This tunnel already has as many streams as it may.
    TooMany,
    /// The connector didn't answer within [`OPEN_TIMEOUT`].
    Timeout,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(reason) => write!(f, "the Rollcall Connector refused: {reason}"),
            Self::Gone => write!(f, "the Rollcall Connector isn't connected"),
            Self::TooMany => write!(
                f,
                "too many connections are open through the Rollcall Connector"
            ),
            Self::Timeout => write!(f, "the Rollcall Connector didn't answer in time"),
        }
    }
}

impl std::error::Error for OpenError {}

/// Why a driver stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// The other side closed the channel.
    Closed,
    /// This side closed the tunnel ([`Mux::close`]).
    Stopped,
    /// The channel failed; its error.
    Failed(String),
    /// The other side didn't keep to the protocol; how.
    Protocol(String),
}

/// Why the first frames didn't make a tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handshake {
    /// The other side speaks this protocol version, not ours.
    Protocol(u16),
    /// The first frame wasn't the one that comes first, or wasn't a frame.
    Unexpected,
    /// The channel closed or failed.
    Closed,
    /// Nothing came within [`HANDSHAKE_TIMEOUT`].
    Timeout,
}

impl fmt::Display for Handshake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protocol(version) => write!(f, "the other side speaks protocol {version}"),
            Self::Unexpected => write!(f, "the first frame wasn't the expected one"),
            Self::Closed => write!(f, "the connection closed"),
            Self::Timeout => write!(f, "nothing came in time"),
        }
    }
}

impl std::error::Error for Handshake {}

/// The server's half of the first frames: reads the connector's `Hello` and, if
/// it speaks our protocol, answers `Welcome`.
///
/// On [`Handshake::Protocol`] nothing has been sent: the caller still has the
/// channel and closes it the way its transport says a version is refused.
/// That answer needs only the hello's first three bytes, so a later version
/// gets it however the rest of its hello is laid out.
pub async fn accept<S, R, E>(sink: &mut S, stream: &mut R) -> Result<Hello, Handshake>
where
    S: Sink<Vec<u8>> + Unpin,
    R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
{
    let Frame::Hello(hello) = first(stream).await? else {
        return Err(Handshake::Unexpected);
    };
    if hello.protocol != PROTOCOL {
        return Err(Handshake::Protocol(hello.protocol));
    }
    say(sink, Frame::Welcome { protocol: PROTOCOL }).await?;
    Ok(hello)
}

/// The connector's half of the first frames: sends `hello` (as protocol
/// [`PROTOCOL`], whatever it says) and waits for the server's `Welcome`.
pub async fn greet<S, R, E>(sink: &mut S, stream: &mut R, hello: Hello) -> Result<(), Handshake>
where
    S: Sink<Vec<u8>> + Unpin,
    R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
{
    let hello = Hello {
        protocol: PROTOCOL,
        ..hello
    };
    say(sink, Frame::Hello(hello)).await?;
    match first(stream).await? {
        Frame::Welcome { protocol: PROTOCOL } => Ok(()),
        Frame::Welcome { protocol } => Err(Handshake::Protocol(protocol)),
        _ => Err(Handshake::Unexpected),
    }
}

async fn first<R, E>(stream: &mut R) -> Result<Frame, Handshake>
where
    R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
{
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.next()).await {
        Err(_) => Err(Handshake::Timeout),
        Ok(None | Some(Err(_))) => Err(Handshake::Closed),
        Ok(Some(Ok(bytes))) => match protocol_of(&bytes) {
            // Said before the rest is read: another version may lay it out
            // another way.
            Some(other) if other != PROTOCOL => Err(Handshake::Protocol(other)),
            _ => Frame::decode(&bytes).map_err(|_| Handshake::Unexpected),
        },
    }
}

async fn say<S>(sink: &mut S, frame: Frame) -> Result<(), Handshake>
where
    S: Sink<Vec<u8>> + Unpin,
{
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, sink.send(frame.encode())).await {
        Err(_) => Err(Handshake::Timeout),
        Ok(Err(_)) => Err(Handshake::Closed),
        Ok(Ok(())) => Ok(()),
    }
}

// --- What both ends keep ----------------------------------------------------

/// One stream, as one end of the tunnel knows it.
struct Slot {
    /// Server: who waits for the connector to say it is open.
    opening: Option<oneshot::Sender<Result<(), OpenError>>>,
    /// Connector: the connect function is still running.
    dialing: bool,
    /// Bytes received and not yet read: never more than [`INITIAL_CREDIT`] of
    /// them. The memory under them grows by doubling, so it can be up to
    /// twice that; it is given back when the reader has taken everything.
    inbox: VecDeque<u8>,
    /// How many more bytes the other end may send.
    may_receive: u32,
    /// Bytes the reader took that haven't been granted back yet.
    taken: u32,
    reader: Option<Waker>,
    /// The other end closed the stream.
    ended: bool,
    /// Connector: woken when the other end closes the stream.
    watcher: Option<Waker>,
    /// How many more bytes this end may send.
    may_send: u32,
    /// The one frame's worth of bytes waiting to be sent.
    out: Vec<u8>,
    writer: Option<Waker>,
    /// This end let go of the stream with bytes still to send: they go, then
    /// a `Close`, then the slot.
    closing: bool,
}

impl Slot {
    fn new() -> Self {
        Self {
            opening: None,
            dialing: false,
            inbox: VecDeque::new(),
            may_receive: INITIAL_CREDIT,
            taken: 0,
            reader: None,
            ended: false,
            watcher: None,
            may_send: INITIAL_CREDIT,
            out: Vec::new(),
            writer: None,
            closing: false,
        }
    }

    /// In use: neither end has closed it.
    fn live(&self) -> bool {
        !self.ended && !self.closing
    }
}

struct Shared {
    streams: BTreeMap<u32, Slot>,
    /// Frames to send that aren't a stream's bytes, oldest first.
    queue: VecDeque<Frame>,
    /// Whether this end sends lists: the connector's does.
    lists: bool,
    /// Connector: a list to send. Only the newest is kept.
    list: Option<Vec<ListEntry>>,
    /// Woken when there is something to send.
    driver: Option<Waker>,
    /// The tunnel is over.
    gone: bool,
    /// The queue passed its limit.
    flooded: bool,
    /// Server: the id of the next stream.
    next_id: u32,
    /// The stream whose bytes were sent last, for taking turns.
    served: u32,
}

impl Shared {
    fn wake_driver(&mut self) {
        wake(&mut self.driver);
    }

    fn send(&mut self, frame: Frame) {
        if self.queue.len() >= QUEUE_LIMIT {
            self.flooded = true;
        } else {
            self.queue.push_back(frame);
        }
        self.wake_driver();
    }

    fn live(&self) -> usize {
        self.streams.values().filter(|slot| slot.live()).count()
    }

    /// Whether one more stream fits.
    fn has_room(&self) -> bool {
        self.live() < MAX_STREAMS && self.streams.len() < MAX_SLOTS
    }
}

type Lock = Arc<Mutex<Shared>>;

/// Nothing is ever awaited, and nothing of anyone else's is called, with the
/// lock held; a panic with it held leaves nothing half-done worth refusing.
fn lock(shared: &Lock) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wake(waker: &mut Option<Waker>) {
    if let Some(waker) = waker.take() {
        waker.wake();
    }
}

/// Ends the tunnel: every stream fails, every open in progress is told.
fn shut(shared: &Lock) {
    let mut s = lock(shared);
    if s.gone {
        return;
    }
    s.gone = true;
    for slot in s.streams.values_mut() {
        wake(&mut slot.reader);
        wake(&mut slot.writer);
        wake(&mut slot.watcher);
    }
    // Dropping a slot drops its `opening` sender, which says "gone".
    s.streams.clear();
    s.queue.clear();
    s.list = None;
    s.wake_driver();
}

/// Ends the tunnel when the driver goes, however it goes.
struct ShutOnDrop(Lock);

impl Drop for ShutOnDrop {
    fn drop(&mut self) {
        shut(&self.0);
    }
}

/// What a stream's reads and writes fail with once the whole tunnel is
/// over: inside an [`io::Error`] of the kind `ConnectionAborted`, so the
/// one who held the stream can tell the tunnel ending from the printer
/// hanging up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunnelEnded;

impl fmt::Display for TunnelEnded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the Rollcall Connector's connection ended")
    }
}

impl std::error::Error for TunnelEnded {}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, TunnelEnded)
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the stream is closed")
}

// --- A stream ---------------------------------------------------------------

/// One byte stream through the tunnel.
///
/// Reading gives the bytes the other end wrote, then the end once it closed
/// the stream. Writing waits while the other end's reader is behind.
/// `shutdown`, or dropping the stream, sends what was written and closes it
/// both ways: there is no closing one way only. After a `shutdown` reads
/// give the end at once and what wasn't read is gone, so "send, shut down,
/// read the answer" doesn't work here: read first, then shut down. (When
/// the other end closed first, `shutdown` changes nothing and what it sent
/// can still be read.) A reader waiting in another task is woken.
///
/// If the whole tunnel ends, reads and writes fail with `ConnectionAborted`
/// from then on, also for bytes that had arrived and weren't read yet, and
/// also on a stream the other end had already closed: what is read to its
/// end without an error is all of it.
pub struct Stream {
    shared: Lock,
    id: u32,
}

/// Says whether a stream is still open, for someone who doesn't hold the
/// stream itself (see [`Stream::watch`]).
#[derive(Clone)]
pub struct Open {
    shared: Lock,
    id: u32,
}

impl Open {
    /// Whether the stream is open right now: the tunnel is there, neither
    /// end has closed the stream, and it hasn't been dropped. A stream's
    /// number is never used again in a tunnel, so this is never another
    /// stream's answer.
    pub fn is_open(&self) -> bool {
        let s = lock(&self.shared);
        !s.gone && s.streams.get(&self.id).is_some_and(Slot::live)
    }
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream").field("id", &self.id).finish()
    }
}

impl Stream {
    /// Something to ask later whether this stream is still open, after the
    /// stream itself has been handed on.
    pub fn watch(&self) -> Open {
        Open {
            shared: self.shared.clone(),
            id: self.id,
        }
    }

    /// Closes the stream from this end, once.
    fn finish(&self) {
        let mut s = lock(&self.shared);
        let id = self.id;
        let Some(slot) = s.streams.get_mut(&id) else {
            return;
        };
        if slot.closing {
            return;
        }
        // Whoever waits on it in another task finds it closed.
        wake(&mut slot.reader);
        wake(&mut slot.writer);
        if slot.ended {
            // The other end already forgot it: nothing to tell.
            s.streams.remove(&id);
            return;
        }
        if !slot.out.is_empty() {
            // What was written still goes; the driver closes after it.
            slot.closing = true;
            slot.inbox = VecDeque::new();
            s.wake_driver();
            return;
        }
        let opening = slot.opening.is_some();
        s.streams.remove(&id);
        if opening {
            // An `Open` that hasn't been sent yet needn't be.
            let unsent = s
                .queue
                .iter()
                .position(|frame| matches!(frame, Frame::Open { id: queued, .. } if *queued == id));
            if let Some(at) = unsent {
                s.queue.remove(at);
                return;
            }
        }
        s.send(Frame::Close { id });
    }

    /// Whether the other end closed the stream.
    fn peer_closed(&self) -> bool {
        lock(&self.shared)
            .streams
            .get(&self.id)
            .is_some_and(|slot| slot.ended)
    }

    /// Connector: the connection is made. False if the server gave up meanwhile.
    fn accept(&self) -> bool {
        let mut s = lock(&self.shared);
        match s.streams.get_mut(&self.id) {
            Some(slot) if slot.live() => {
                slot.dialing = false;
                s.send(Frame::Opened { id: self.id });
                true
            }
            _ => false,
        }
    }

    /// Connector: the connection wasn't made.
    fn refuse(self, refusal: Refusal) {
        let mut s = lock(&self.shared);
        if s.streams.remove(&self.id).is_some_and(|slot| slot.live()) {
            s.send(Frame::Refused {
                id: self.id,
                code: refusal.code,
                reason: refusal.reason,
            });
        }
        // Dropping `self` now finds no slot and says nothing more.
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.finish();
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut s = lock(&self.shared);
        if s.gone {
            return Poll::Ready(Err(gone()));
        }
        let Some(slot) = s.streams.get_mut(&self.id).filter(|slot| !slot.closing) else {
            // Closed from this end: the end.
            return Poll::Ready(Ok(()));
        };
        let len = buf.remaining().min(slot.inbox.len());
        if len == 0 {
            if slot.ended || buf.remaining() == 0 {
                return Poll::Ready(Ok(()));
            }
            slot.reader = Some(cx.waker().clone());
            return Poll::Pending;
        }
        let (front, back) = slot.inbox.as_slices();
        let from_front = len.min(front.len());
        buf.put_slice(&front[..from_front]);
        buf.put_slice(&back[..len - from_front]);
        slot.inbox.drain(..len);
        if slot.inbox.is_empty() && slot.inbox.capacity() > GRANT_STEP as usize {
            // A burst's memory isn't kept for a stream that has gone quiet.
            slot.inbox = VecDeque::new();
        }
        if !slot.ended {
            // `len` is at most the window, so this fits.
            slot.taken += len as u32;
            if slot.taken >= GRANT_STEP {
                s.wake_driver();
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut s = lock(&self.shared);
        if s.gone {
            return Poll::Ready(Err(gone()));
        }
        let Some(slot) = s.streams.get_mut(&self.id).filter(|slot| slot.live()) else {
            return Poll::Ready(Err(closed()));
        };
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        // As much as fits in the frame that is waiting and in the credit.
        let len = buf
            .len()
            .min(MAX_DATA - slot.out.len())
            .min(slot.may_send as usize);
        if len == 0 {
            slot.writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        slot.out.extend_from_slice(&buf[..len]);
        slot.may_send -= len as u32;
        s.wake_driver();
        Poll::Ready(Ok(len))
    }

    /// Done once everything written has been handed to the channel.
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut s = lock(&self.shared);
        if s.gone {
            return Poll::Ready(Err(gone()));
        }
        match s.streams.get_mut(&self.id) {
            Some(slot) if slot.live() && !slot.out.is_empty() => {
                slot.writer = Some(cx.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.as_mut().poll_flush(cx) {
            Poll::Ready(Ok(())) => {
                // After the other end closed there is nothing to close, and
                // what it sent stays for the reader.
                if !self.peer_closed() {
                    self.finish();
                }
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

// --- The server's handle ----------------------------------------------------

/// The server's end of a tunnel: opens streams through the connector.
///
/// Cheap to clone; every clone is the same tunnel.
#[derive(Clone)]
pub struct Mux {
    shared: Lock,
    hello: Arc<Hello>,
    list: watch::Receiver<Vec<ListEntry>>,
}

impl fmt::Debug for Mux {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mux").field("hello", &self.hello).finish()
    }
}

impl Mux {
    /// The server's end, over a channel on which [`accept`] already read the
    /// connector's `hello`. The tunnel works while the driver is polled: spawn
    /// it, or await it. Dropping the driver ends the tunnel.
    pub fn server<S, R, E>(sink: S, stream: R, hello: Hello) -> (Mux, Driver<S, R>)
    where
        S: Sink<Vec<u8>> + Unpin,
        R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
    {
        let shared = new_shared(false);
        let (list, listed) = watch::channel(Vec::new());
        let mux = Mux {
            shared: shared.clone(),
            hello: Arc::new(hello),
            list: listed,
        };
        let driver = Driver {
            sink,
            stream,
            role: Role::Server { list },
            guard: ShutOnDrop(shared),
        };
        (mux, driver)
    }

    /// The connector's end, over a channel on which [`greet`] was already
    /// welcomed. For each stream the server opens, `on_open` is called with
    /// the address and port; what it returns is joined to the stream, or its
    /// error is the reason the server is given. `on_open` decides what may be
    /// connected to: nothing here does.
    ///
    /// The connections run as tasks of the runtime the driver is polled on,
    /// and end with the driver.
    pub fn connector<S, R, E, F, Fut>(sink: S, stream: R, on_open: F) -> Driver<S, R>
    where
        S: Sink<Vec<u8>> + Unpin,
        R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
        F: Fn(String, u16) -> Fut + Send + 'static,
        Fut: Future<Output = Result<BoxIo, Refusal>> + Send + 'static,
    {
        Driver {
            sink,
            stream,
            role: Role::Connector(Connector {
                on_open: Box::new(move |host, port| Box::pin(on_open(host, port))),
                tasks: JoinSet::new(),
                running: HashMap::new(),
                last_id: None,
            }),
            guard: ShutOnDrop(new_shared(true)),
        }
    }

    /// Asks the connector to connect to `host:port` and gives the stream once it
    /// has. The address goes to the connector as it is: nothing is resolved or
    /// connected to on this side.
    pub async fn open(&self, host: &str, port: u16) -> Result<Stream, OpenError> {
        if !valid_host(host) {
            return Err(OpenError::Refused(Refusal::other(
                "That address isn't one a Rollcall Connector can connect to.",
            )));
        }
        let (answer, answered) = oneshot::channel();
        // From here the stream closes itself if this future is dropped.
        let stream = {
            let mut s = lock(&self.shared);
            if s.gone {
                return Err(OpenError::Gone);
            }
            if !s.has_room() || s.queue.len() >= QUEUE_FULL || s.next_id == u32::MAX {
                return Err(OpenError::TooMany);
            }
            let id = s.next_id;
            s.next_id += 1;
            let mut slot = Slot::new();
            slot.opening = Some(answer);
            s.streams.insert(id, slot);
            s.send(Frame::Open {
                id,
                host: host.to_string(),
                port,
            });
            Stream {
                shared: self.shared.clone(),
                id,
            }
        };
        match tokio::time::timeout(OPEN_TIMEOUT, answered).await {
            Ok(Ok(Ok(()))) => Ok(stream),
            Ok(Ok(Err(refused))) => Err(refused),
            // The slot went without an answer: the tunnel ended.
            Ok(Err(_)) => Err(OpenError::Gone),
            Err(_) => Err(OpenError::Timeout),
        }
    }

    /// The connector's list of approved printers, as it last sent it: empty
    /// until it has. Already cleaned and cut to the protocol's limits; what a
    /// kind or an address means is for the caller to check.
    pub fn list(&self) -> watch::Receiver<Vec<ListEntry>> {
        self.list.clone()
    }

    /// Whether the connector has sent a list yet. Until it has, what it serves
    /// isn't known: an empty [`Mux::list`] then doesn't mean it serves
    /// nothing.
    pub fn has_list(&self) -> bool {
        // This receiver is only ever cloned, never read, so it has "changed"
        // once anything was sent.
        self.list.has_changed().unwrap_or(true)
    }

    /// What the connector said about itself when it connected.
    pub fn hello(&self) -> Hello {
        (*self.hello).clone()
    }

    /// Ends the tunnel now: every stream fails and the driver returns
    /// [`Ended::Stopped`].
    pub fn close(&self) {
        shut(&self.shared);
    }

    /// Whether the tunnel is over.
    pub fn is_gone(&self) -> bool {
        lock(&self.shared).gone
    }
}

fn new_shared(lists: bool) -> Lock {
    Arc::new(Mutex::new(Shared {
        streams: BTreeMap::new(),
        queue: VecDeque::new(),
        lists,
        list: None,
        driver: None,
        gone: false,
        flooded: false,
        next_id: 1,
        served: 0,
    }))
}

/// Tells the server what is on the connector's list.
#[derive(Clone)]
pub struct Lists(Lock);

impl Lists {
    /// Sends the list: call it before the driver runs for the list "on
    /// connect", and again whenever the list changes. Only the newest list
    /// not yet sent is kept. On the server's end, which has no list to
    /// send, it does nothing.
    pub fn set(&self, entries: Vec<ListEntry>) {
        let mut s = lock(&self.0);
        if !s.gone && s.lists {
            s.list = Some(entries);
            s.wake_driver();
        }
    }
}

// --- The driver -------------------------------------------------------------

enum Role {
    Server { list: watch::Sender<Vec<ListEntry>> },
    Connector(Connector),
}

struct Connector {
    on_open: Box<dyn Fn(String, u16) -> Dial + Send>,
    /// One task per stream: the dial, then the relay. Dropped, they stop.
    tasks: JoinSet<u32>,
    running: HashMap<u32, AbortHandle>,
    /// Ids only go up, so a stream's task can never meet a newer stream with
    /// its id.
    last_id: Option<u32>,
}

/// Runs one end of a tunnel: a future that ends when the tunnel does.
///
/// Dropping it ends the tunnel too.
pub struct Driver<S, R> {
    // The sink first: dropped first, so the other end sees the channel close
    // before it sees its own sends fail.
    sink: S,
    stream: R,
    role: Role,
    guard: ShutOnDrop,
}

impl<S, R> Driver<S, R> {
    /// The handle that sends the connector's list of approved printers. Only a
    /// connector's driver sends anything through it.
    pub fn lists(&self) -> Lists {
        Lists(self.guard.0.clone())
    }

    /// Ends the tunnel and gives the channel back, to close it properly.
    pub fn into_inner(self) -> (S, R) {
        (self.sink, self.stream)
    }
}

impl<S, R, E> Future for Driver<S, R>
where
    S: Sink<Vec<u8>> + Unpin,
    S::Error: fmt::Display,
    R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
    E: fmt::Display,
{
    type Output = Ended;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Ended> {
        match self.turn(cx) {
            Some(ended) => {
                shut(&self.guard.0);
                Poll::Ready(ended)
            }
            None => Poll::Pending,
        }
    }
}

impl<S, R, E> Driver<S, R>
where
    S: Sink<Vec<u8>> + Unpin,
    S::Error: fmt::Display,
    R: Messages<Item = Result<Vec<u8>, E>> + Unpin,
    E: fmt::Display,
{
    /// Reads what has come and writes what can go. `Some` when the tunnel is over.
    fn turn(&mut self, cx: &mut Context<'_>) -> Option<Ended> {
        {
            // First, so that nothing queued while this runs is missed.
            let mut s = lock(&self.guard.0);
            if s.gone {
                return Some(Ended::Stopped);
            }
            if !s.driver.as_ref().is_some_and(|w| w.will_wake(cx.waker())) {
                s.driver = Some(cx.waker().clone());
            }
        }

        // Reading never waits for anything but the channel.
        let mut read = 0;
        loop {
            if read == BUDGET {
                cx.waker().wake_by_ref();
                break;
            }
            match Pin::new(&mut self.stream).poll_next(cx) {
                Poll::Pending => break,
                Poll::Ready(None) => return Some(Ended::Closed),
                Poll::Ready(Some(Err(e))) => return Some(Ended::Failed(e.to_string())),
                Poll::Ready(Some(Ok(bytes))) => {
                    if let Err(broken) = self.receive(&bytes) {
                        return Some(Ended::Protocol(broken));
                    }
                }
            }
            read += 1;
        }
        if lock(&self.guard.0).flooded {
            return Some(Ended::Protocol(
                "too many frames are waiting to be sent".to_string(),
            ));
        }
        if let Role::Connector(connector) = &mut self.role {
            connector.reap(cx);
        }

        let mut written = 0;
        loop {
            if written == BUDGET {
                cx.waker().wake_by_ref();
                break;
            }
            match Pin::new(&mut self.sink).poll_ready(cx) {
                Poll::Pending => break,
                Poll::Ready(Err(e)) => return Some(Ended::Failed(e.to_string())),
                Poll::Ready(Ok(())) => {}
            }
            let Some(frame) = next_frame(&mut lock(&self.guard.0)) else {
                break;
            };
            if let Err(e) = Pin::new(&mut self.sink).start_send(frame.encode()) {
                return Some(Ended::Failed(e.to_string()));
            }
            written += 1;
        }
        if let Poll::Ready(Err(e)) = Pin::new(&mut self.sink).poll_flush(cx) {
            return Some(Ended::Failed(e.to_string()));
        }
        None
    }

    /// Takes in one message. `Err` says how it broke the protocol.
    fn receive(&mut self, bytes: &[u8]) -> Result<(), String> {
        let frame = Frame::decode(bytes).map_err(|e| e.to_string())?;
        let shared = self.guard.0.clone();
        let mut s = lock(&shared);
        if let (Role::Server { .. }, Some(id)) = (&self.role, stream_of(&frame))
            && id >= s.next_id
        {
            // Late frames for a stream that is over are ignored below; one
            // for a stream this side never asked for can't be late.
            return Err("a frame for a stream that was never opened".to_string());
        }
        match (frame, &mut self.role) {
            (Frame::Data { id, bytes }, _) => {
                // A stream that isn't, or is over: not an error, since the
                // other end may not know yet.
                let Some(slot) = s.streams.get_mut(&id).filter(|slot| slot.live()) else {
                    return Ok(());
                };
                if bytes.len() > slot.may_receive as usize {
                    return Err("more bytes than the stream's window allows".to_string());
                }
                slot.may_receive -= bytes.len() as u32;
                slot.inbox.extend(bytes);
                wake(&mut slot.reader);
            }
            (Frame::Window { id, credit }, _) => {
                let Some(slot) = s.streams.get_mut(&id).filter(|slot| slot.live()) else {
                    return Ok(());
                };
                match slot.may_send.checked_add(credit) {
                    Some(total) if total <= INITIAL_CREDIT => slot.may_send = total,
                    _ => return Err("more credit than a window".to_string()),
                }
                wake(&mut slot.writer);
            }
            (Frame::Close { id }, role) => {
                let Some(slot) = s.streams.get_mut(&id) else {
                    return Ok(());
                };
                if let Some(answer) = slot.opening.take() {
                    s.streams.remove(&id);
                    let _ = answer.send(Err(OpenError::Refused(Refusal::other(
                        "The Rollcall Connector closed the connection before it opened.",
                    ))));
                } else if slot.dialing || slot.closing {
                    // Nobody is reading or writing it: nothing to keep.
                    wake(&mut slot.reader);
                    wake(&mut slot.writer);
                    s.streams.remove(&id);
                    if let Role::Connector(connector) = role
                        && let Some(task) = connector.running.remove(&id)
                    {
                        task.abort();
                    }
                } else {
                    // What was received can still be read; nothing more goes.
                    slot.ended = true;
                    slot.out = Vec::new();
                    wake(&mut slot.reader);
                    wake(&mut slot.writer);
                    wake(&mut slot.watcher);
                }
            }
            (Frame::Opened { id }, Role::Server { .. }) => {
                if let Some(answer) = s.streams.get_mut(&id).and_then(|slot| slot.opening.take()) {
                    // If nobody waits any more, the stream closes as it is dropped.
                    let _ = answer.send(Ok(()));
                }
            }
            (Frame::Refused { id, code, reason }, Role::Server { .. }) => {
                if s.streams
                    .get(&id)
                    .is_some_and(|slot| slot.opening.is_some())
                    && let Some(answer) = s.streams.remove(&id).and_then(|slot| slot.opening)
                {
                    let _ = answer.send(Err(OpenError::Refused(Refusal { code, reason })));
                }
            }
            (Frame::List { entries }, Role::Server { list }) => {
                list.send_replace(entries);
            }
            (Frame::Open { id, host, port }, Role::Connector(connector)) => {
                if connector.last_id.is_some_and(|last| id <= last) {
                    s.send(Frame::Refused {
                        id,
                        code: RefusalCode::Other,
                        reason: "That connection's number was already used.".to_string(),
                    });
                    return Ok(());
                }
                connector.last_id = Some(id);
                if !s.has_room() {
                    s.send(Frame::Refused {
                        id,
                        code: RefusalCode::TooMany,
                        reason: TOO_MANY.to_string(),
                    });
                    return Ok(());
                }
                let mut slot = Slot::new();
                slot.dialing = true;
                s.streams.insert(id, slot);
                let stream = Stream {
                    shared: shared.clone(),
                    id,
                };
                drop(s);
                let dial = (connector.on_open)(host, port);
                let task = connector.tasks.spawn(serve(stream, dial));
                connector.running.insert(id, task);
            }
            (Frame::Hello(_) | Frame::Welcome { .. } | Frame::Open { .. }, Role::Server { .. })
            | (
                Frame::Hello(_)
                | Frame::Welcome { .. }
                | Frame::Opened { .. }
                | Frame::Refused { .. }
                | Frame::List { .. },
                Role::Connector(_),
            ) => return Err("a frame this side doesn't take".to_string()),
        }
        Ok(())
    }
}

impl Connector {
    /// Forgets the tasks that are done.
    fn reap(&mut self, cx: &mut Context<'_>) {
        while let Poll::Ready(Some(done)) = self.tasks.poll_join_next(cx) {
            match done {
                Ok(id) => {
                    self.running.remove(&id);
                }
                // Stopped or panicked, and it can't say which stream it was.
                Err(_) => self.running.retain(|_, task| !task.is_finished()),
            }
        }
    }
}

/// The stream a frame is about, if it is about one the server opened.
fn stream_of(frame: &Frame) -> Option<u32> {
    match frame {
        Frame::Opened { id }
        | Frame::Refused { id, .. }
        | Frame::Data { id, .. }
        | Frame::Window { id, .. }
        | Frame::Close { id } => Some(*id),
        Frame::Hello(_) | Frame::Welcome { .. } | Frame::List { .. } | Frame::Open { .. } => None,
    }
}

/// The next frame to send, if there is one: queued frames, then the list,
/// then credit, then one stream's bytes, the streams taking turns.
fn next_frame(s: &mut Shared) -> Option<Frame> {
    if let Some(frame) = s.queue.pop_front() {
        return Some(frame);
    }
    if let Some(entries) = s.list.take() {
        return Some(Frame::List { entries });
    }
    for (id, slot) in &mut s.streams {
        if slot.live() && slot.taken >= GRANT_STEP {
            let credit = std::mem::take(&mut slot.taken);
            slot.may_receive += credit;
            return Some(Frame::Window { id: *id, credit });
        }
    }
    let waiting = |(_, slot): &(&u32, &Slot)| !slot.out.is_empty() || slot.closing;
    let id = *s
        .streams
        .range((Bound::Excluded(s.served), Bound::Unbounded))
        .chain(s.streams.range(..=s.served))
        .find(waiting)?
        .0;
    s.served = id;
    let slot = s.streams.get_mut(&id)?;
    if slot.out.is_empty() {
        // Let go of, and everything it wrote has gone.
        s.streams.remove(&id);
        return Some(Frame::Close { id });
    }
    let bytes = std::mem::take(&mut slot.out);
    wake(&mut slot.writer);
    Some(Frame::Data { id, bytes })
}

/// Connector: one stream, from the dial to its end. Gives the stream's id.
async fn serve(stream: Stream, dial: Dial) -> u32 {
    let id = stream.id;
    match dial.await {
        Err(refusal) => stream.refuse(refusal),
        Ok(io) => {
            if stream.accept() {
                relay(stream, io).await;
            }
        }
    }
    id
}

/// Copies both ways between a stream and what the connector connected it to.
///
/// It is over when the server's bytes have all gone to the printer and the
/// server closed, when the printer hangs up (the stream is then closed both
/// ways: there is no half-close), or when either can't be written to. What
/// the server wrote before it closed is never dropped because of what the
/// printer does meanwhile: the printer is only given up on after
/// [`DRAIN_TIMEOUT`] of not taking it.
async fn relay(stream: Stream, io: BoxIo) {
    let (shared, id) = (stream.shared.clone(), stream.id);
    let server_closed = || {
        lock(&shared)
            .streams
            .get(&id)
            .is_some_and(|slot| slot.ended)
    };
    let (mut from_server, mut to_server) = tokio::io::split(stream);
    let (mut from_printer, mut to_printer) = tokio::io::split(io);
    let up = async {
        // Ends when the server closed and everything it sent has gone, or
        // when the printer stopped taking bytes.
        let _ = tokio::io::copy(&mut from_server, &mut to_printer).await;
        let _ = to_printer.shutdown().await;
    };
    let down = async {
        // Ends when the printer hung up, or when the server closed. Only the
        // first closes the stream; after the second, `shutdown` does nothing.
        if tokio::io::copy(&mut from_printer, &mut to_server)
            .await
            .is_ok()
        {
            let _ = to_server.shutdown().await;
        }
    };
    let both = async {
        tokio::pin!(up);
        tokio::select! {
            () = &mut up => {}
            () = down => {
                // The server closed: what it sent before still goes.
                if server_closed() {
                    up.await;
                }
            }
        }
    };
    let given_up = async {
        closed_by_peer(&shared, id).await;
        tokio::time::sleep(DRAIN_TIMEOUT).await;
    };
    tokio::select! {
        () = both => {}
        () = given_up => {}
    }
}

/// Waits until the other end has closed the stream, or the stream is no more.
async fn closed_by_peer(shared: &Lock, id: u32) {
    std::future::poll_fn(|cx| {
        let mut s = lock(shared);
        match s.streams.get_mut(&id) {
            Some(slot) if !slot.ended => {
                slot.watcher = Some(cx.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(()),
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::super::frame::{MAX_FRAME, MAX_HOST};
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
    use tokio::sync::mpsc;
    use tokio::task::JoinHandle;
    use tokio::time::timeout;

    /// Long enough for anything here that works; short enough for a hang to
    /// fail the test and not the whole run.
    const SOON: Duration = Duration::from_secs(20);

    // --- A message channel in memory, with a small, fixed room -------------

    struct Pipe {
        queue: VecDeque<Vec<u8>>,
        room: usize,
        closed: bool,
        reader: Option<Waker>,
        writer: Option<Waker>,
    }

    struct PipeSink(Arc<Mutex<Pipe>>);
    struct PipeStream(Arc<Mutex<Pipe>>);

    /// Messages wait in the pipe until read; with `room` waiting, the sink
    /// isn't ready, as a WebSocket whose other side reads slowly isn't.
    fn pipe(room: usize) -> (PipeSink, PipeStream) {
        let pipe = Arc::new(Mutex::new(Pipe {
            queue: VecDeque::new(),
            room,
            closed: false,
            reader: None,
            writer: None,
        }));
        (PipeSink(pipe.clone()), PipeStream(pipe))
    }

    fn broken() -> io::Error {
        io::Error::new(io::ErrorKind::BrokenPipe, "the pipe is closed")
    }

    impl Sink<Vec<u8>> for PipeSink {
        type Error = io::Error;

        fn poll_ready(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            let mut pipe = self.0.lock().unwrap();
            if pipe.closed {
                Poll::Ready(Err(broken()))
            } else if pipe.queue.len() >= pipe.room {
                pipe.writer = Some(cx.waker().clone());
                Poll::Pending
            } else {
                Poll::Ready(Ok(()))
            }
        }

        fn start_send(self: Pin<&mut Self>, item: Vec<u8>) -> io::Result<()> {
            let mut pipe = self.0.lock().unwrap();
            if pipe.closed {
                return Err(broken());
            }
            pipe.queue.push_back(item);
            if let Some(waker) = pipe.reader.take() {
                waker.wake();
            }
            Ok(())
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    impl Drop for PipeSink {
        fn drop(&mut self) {
            let mut pipe = self.0.lock().unwrap();
            pipe.closed = true;
            if let Some(waker) = pipe.reader.take() {
                waker.wake();
            }
        }
    }

    impl Messages for PipeStream {
        type Item = io::Result<Vec<u8>>;

        fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            let mut pipe = self.0.lock().unwrap();
            if let Some(next) = pipe.queue.pop_front() {
                if let Some(waker) = pipe.writer.take() {
                    waker.wake();
                }
                Poll::Ready(Some(Ok(next)))
            } else if pipe.closed {
                Poll::Ready(None)
            } else {
                pipe.reader = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    impl Drop for PipeStream {
        fn drop(&mut self) {
            let mut pipe = self.0.lock().unwrap();
            pipe.closed = true;
            if let Some(waker) = pipe.writer.take() {
                waker.wake();
            }
        }
    }

    // --- A server and a connector joined by two pipes -------------------------

    fn hello() -> Hello {
        Hello {
            protocol: PROTOCOL,
            name: "Garage".into(),
            platform: "linux".into(),
            version: "0.1.0".into(),
        }
    }

    /// What the connector dialled: the address, and the printer's end of it.
    type Dialled = (String, u16, DuplexStream);
    type Dial = Pin<Box<dyn Future<Output = Result<BoxIo, Refusal>> + Send>>;

    struct Rig {
        mux: Mux,
        printers: mpsc::UnboundedReceiver<Dialled>,
        lists: Lists,
        server: JoinHandle<Ended>,
        connector: JoinHandle<Ended>,
    }

    impl Rig {
        /// Opens a stream and gives it with the printer's end.
        async fn open(&mut self, host: &str, port: u16) -> (Stream, DuplexStream) {
            let stream = timeout(SOON, self.mux.open(host, port))
                .await
                .expect("the open hangs")
                .expect("the open fails");
            let (dialled, to, printer) = self.printers.recv().await.unwrap();
            assert_eq!((dialled.as_str(), to), (host, port));
            (stream, printer)
        }
    }

    /// A connector whose every dial succeeds and hands the test the printer's
    /// end.
    fn rig() -> Rig {
        rig_refusing(|_, _| None)
    }

    /// The same, but `refuse` may answer a dial with a reason not to.
    fn rig_refusing(refuse: impl Fn(&str, u16) -> Option<Refusal> + Send + 'static) -> Rig {
        let (to_connector, from_server) = pipe(4);
        let (to_server, from_connector) = pipe(4);
        let (dialled, printers) = mpsc::unbounded_channel();
        let connector = Mux::connector(to_server, from_server, dialer(dialled, refuse));
        let lists = connector.lists();
        let (mux, server) = Mux::server(to_connector, from_connector, hello());
        Rig {
            mux,
            printers,
            lists,
            server: tokio::spawn(server),
            connector: tokio::spawn(connector),
        }
    }

    /// The printer's end holds little, so a printer that doesn't read stops
    /// the connector's writes at once.
    fn dialer(
        dialled: mpsc::UnboundedSender<Dialled>,
        refuse: impl Fn(&str, u16) -> Option<Refusal> + Send + 'static,
    ) -> impl Fn(String, u16) -> Dial + Send + 'static {
        move |host, port| {
            let refused = refuse(&host, port);
            let dialled = dialled.clone();
            Box::pin(async move {
                if let Some(reason) = refused {
                    return Err(reason);
                }
                let (near, far) = tokio::io::duplex(1024);
                dialled
                    .send((host, port, far))
                    .map_err(|_| Refusal::other("the test ended"))?;
                Ok(Box::new(near) as BoxIo)
            })
        }
    }

    /// `len` bytes that differ along their length and by `seed`.
    fn pattern(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add((i >> 8) as u8) ^ seed)
            .collect()
    }

    async fn read_exactly(from: &mut (impl AsyncReadExt + Unpin), len: usize) -> Vec<u8> {
        let mut got = vec![0; len];
        timeout(SOON, from.read_exact(&mut got))
            .await
            .expect("the read hangs")
            .expect("the read fails");
        got
    }

    async fn send(sink: &mut PipeSink, frame: Frame) {
        timeout(SOON, sink.send(frame.encode()))
            .await
            .expect("the send hangs")
            .expect("the send fails");
    }

    async fn next(stream: &mut PipeStream) -> Frame {
        let bytes = timeout(SOON, stream.next())
            .await
            .expect("no frame came")
            .expect("the pipe closed")
            .unwrap();
        Frame::decode(&bytes).expect("a frame that doesn't decode")
    }

    fn open_frame(id: u32) -> Frame {
        Frame::Open {
            id,
            host: "192.168.1.20".into(),
            port: 8883,
        }
    }

    /// A server whose other end is the test, with one stream open.
    struct Raw {
        mux: Mux,
        server: JoinHandle<Ended>,
        to_server: PipeSink,
        from_server: PipeStream,
    }

    fn raw_server() -> Raw {
        let (to_connector, from_server) = pipe(64);
        let (to_server, from_connector) = pipe(64);
        let (mux, server) = Mux::server(to_connector, from_connector, hello());
        Raw {
            mux,
            server: tokio::spawn(server),
            to_server,
            from_server,
        }
    }

    impl Raw {
        /// Opens a stream, answering as a connector would.
        async fn open(&mut self) -> (u32, Stream) {
            let mux = self.mux.clone();
            let opening = tokio::spawn(async move { mux.open("192.168.1.20", 8883).await });
            let Frame::Open { id, host, port } = next(&mut self.from_server).await else {
                panic!("not an open");
            };
            assert_eq!((host.as_str(), port), ("192.168.1.20", 8883));
            send(&mut self.to_server, Frame::Opened { id }).await;
            let stream = timeout(SOON, opening).await.unwrap().unwrap().unwrap();
            (id, stream)
        }
    }

    const MIB: usize = 1024 * 1024;
    const WINDOW: usize = INITIAL_CREDIT as usize;

    // --- The tests ----------------------------------------------------------

    #[tokio::test]
    async fn a_stream_carries_bytes_both_ways() {
        let mut rig = rig();
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;

        stream.write_all(b"hello").await.unwrap();
        assert_eq!(read_exactly(&mut printer, 5).await, b"hello");
        printer.write_all(b"world").await.unwrap();
        assert_eq!(read_exactly(&mut stream, 5).await, b"world");

        // Much more than a window, both ways at once.
        let (up, down) = (pattern(MIB, 1), pattern(MIB, 2));
        let (mut read, mut write) = tokio::io::split(stream);
        let (mut printer_read, mut printer_write) = tokio::io::split(printer);
        let (_, _, at_printer, at_server) = tokio::join!(
            async { write.write_all(&up).await.unwrap() },
            async { printer_write.write_all(&down).await.unwrap() },
            read_exactly(&mut printer_read, MIB),
            read_exactly(&mut read, MIB),
        );
        assert!(at_printer == up, "what the printer got differs");
        assert!(at_server == down, "what the server got differs");
        assert_eq!(rig.mux.hello(), hello());
        assert!(!rig.server.is_finished() && !rig.connector.is_finished());
    }

    #[tokio::test]
    async fn a_refused_open_says_why() {
        let mut rig = rig_refusing(|_, port| match port {
            22 => Some(Refusal::not_listed(
                "That printer isn't on this Rollcall Connector's list.",
            )),
            23 => Some(Refusal::unreachable("connection refused")),
            24 => Some(Refusal::other("no")),
            _ => None,
        });
        // The kind of reason arrives with the words.
        for (port, code, reason) in [
            (
                22,
                RefusalCode::NotListed,
                "That printer isn't on this Rollcall Connector's list.",
            ),
            (23, RefusalCode::Unreachable, "connection refused"),
            (24, RefusalCode::Other, "no"),
        ] {
            let refused = rig.mux.open("192.168.1.20", port).await.unwrap_err();
            assert_eq!(refused, OpenError::Refused(Refusal::new(code, reason)));
        }
        // An address no connector could be sent is refused before it goes
        // anywhere.
        for bad in ["", "a\nb", &"h".repeat(MAX_HOST + 1)] {
            assert!(matches!(
                rig.mux.open(bad, 80).await.unwrap_err(),
                OpenError::Refused(_)
            ));
        }
        // A refusal leaves nothing behind: the tunnel still opens streams.
        for _ in 0..MAX_STREAMS + 1 {
            assert!(rig.mux.open("192.168.1.20", 22).await.is_err());
        }
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        stream.write_all(b"ok").await.unwrap();
        assert_eq!(read_exactly(&mut printer, 2).await, b"ok");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_slow_stream_doesnt_stall_another() {
        let mut rig = rig();
        let (slow, slow_printer) = rig.open("192.168.1.20", 8883).await;
        let (mut fast, mut fast_printer) = rig.open("192.168.1.21", 8883).await;

        // Nobody reads the slow stream at either end, and both ends write
        // into it far more than a window holds.
        let (mut slow_read, mut slow_write) = tokio::io::split(slow);
        let (mut slow_printer_read, mut slow_printer_write) = tokio::io::split(slow_printer);
        let (up, down) = (pattern(2 * MIB, 3), pattern(2 * MIB, 4));
        let sent_up = up.clone();
        let stuck_up = tokio::spawn(async move { slow_write.write_all(&sent_up).await });
        let sent_down = down.clone();
        let stuck_down =
            tokio::spawn(async move { slow_printer_write.write_all(&sent_down).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!stuck_up.is_finished() && !stuck_down.is_finished());

        // The other stream still carries megabytes both ways.
        for round in 0..4u8 {
            let (there, back) = (pattern(MIB / 2, round), pattern(MIB / 2, round + 100));
            let (_, at_printer) = tokio::join!(
                async { fast.write_all(&there).await.unwrap() },
                read_exactly(&mut fast_printer, MIB / 2),
            );
            assert!(at_printer == there);
            let (_, at_server) = tokio::join!(
                async { fast_printer.write_all(&back).await.unwrap() },
                read_exactly(&mut fast, MIB / 2),
            );
            assert!(at_server == back);
        }
        // A new stream opens too.
        let (mut third, mut third_printer) = rig.open("192.168.1.22", 80).await;
        third.write_all(b"GET /").await.unwrap();
        assert_eq!(read_exactly(&mut third_printer, 5).await, b"GET /");
        assert!(!stuck_up.is_finished() && !stuck_down.is_finished());

        // The slow stream was only waiting: read at last, it all arrives.
        let (at_printer, at_server) = tokio::join!(
            read_exactly(&mut slow_printer_read, 2 * MIB),
            read_exactly(&mut slow_read, 2 * MIB),
        );
        assert!(at_printer == up && at_server == down);
        timeout(SOON, stuck_up).await.unwrap().unwrap().unwrap();
        timeout(SOON, stuck_down).await.unwrap().unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn both_windows_full_doesnt_deadlock() {
        let mut rig = rig();
        let (stream, printer) = rig.open("192.168.1.20", 8883).await;
        let (mut read, mut write) = tokio::io::split(stream);
        let (mut printer_read, mut printer_write) = tokio::io::split(printer);

        // Both ends write until they can't, and neither reads.
        let (up, down) = (pattern(3 * MIB, 5), pattern(3 * MIB, 6));
        let sent_up = up.clone();
        let writing_up = tokio::spawn(async move {
            write.write_all(&sent_up).await.unwrap();
            write
        });
        let sent_down = down.clone();
        let writing_down = tokio::spawn(async move {
            printer_write.write_all(&sent_down).await.unwrap();
            printer_write
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!writing_up.is_finished() && !writing_down.is_finished());

        // Control frames still get through while both windows are full...
        let (mut other, mut other_printer) = rig.open("192.168.1.21", 80).await;
        other.write_all(b"ping").await.unwrap();
        assert_eq!(read_exactly(&mut other_printer, 4).await, b"ping");

        // ...and once each end reads, everything arrives.
        let (at_printer, at_server) = tokio::join!(
            read_exactly(&mut printer_read, 3 * MIB),
            read_exactly(&mut read, 3 * MIB),
        );
        assert!(at_printer == up && at_server == down);
        timeout(SOON, writing_up).await.unwrap().unwrap();
        timeout(SOON, writing_down).await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn closing_mid_data_ends_the_reader() {
        let mut rig = rig();

        // The printer hangs up after some bytes: the server reads them, then
        // the end.
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        let sent = pattern(100_000, 7);
        let (_, got) = tokio::join!(
            async {
                printer.write_all(&sent).await.unwrap();
                drop(printer);
            },
            async {
                let mut got = Vec::new();
                timeout(SOON, stream.read_to_end(&mut got))
                    .await
                    .expect("the reader never ends")
                    .unwrap();
                got
            }
        );
        assert!(got == sent);
        // Writing to it now fails, and doesn't hang.
        let wrote = timeout(SOON, async {
            stream.write_all(&[0; 10]).await?;
            stream.flush().await
        })
        .await
        .expect("the write hangs");
        assert_eq!(wrote.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        drop(stream);

        // The server hangs up after some bytes: the printer reads them, then
        // the end.
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        let sent = pattern(100_000, 8);
        let (wrote, got) = tokio::join!(
            async {
                stream.write_all(&sent).await?;
                stream.shutdown().await
            },
            async {
                let mut got = Vec::new();
                timeout(SOON, printer.read_to_end(&mut got))
                    .await
                    .expect("the printer's reader never ends")
                    .unwrap();
                got
            }
        );
        wrote.unwrap();
        assert!(got == sent);

        // The server drops a stream whose other end is stuck writing into a
        // full window: the connector lets go of the printer.
        let (mut stream, printer) = rig.open("192.168.1.20", 8883).await;
        let (mut printer_read, mut printer_write) = tokio::io::split(printer);
        let stuck =
            tokio::spawn(async move { printer_write.write_all(&pattern(2 * MIB, 9)).await });
        assert_eq!(read_exactly(&mut stream, 10_000).await, pattern(10_000, 9));
        drop(stream);
        let ended = timeout(SOON, stuck)
            .await
            .expect("the printer's writer hangs");
        assert!(ended.unwrap().is_err());
        let mut rest = Vec::new();
        timeout(SOON, printer_read.read_to_end(&mut rest))
            .await
            .expect("the printer's reader never ends")
            .unwrap();

        // The slots all came back.
        let mut held = Vec::new();
        for _ in 0..MAX_STREAMS {
            held.push(rig.open("192.168.1.20", 8883).await);
        }
        drop(held);

        // The whole tunnel goes mid-data: a reader gets an error, not a quiet end.
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        printer.write_all(b"half").await.unwrap();
        assert_eq!(read_exactly(&mut stream, 4).await, b"half");
        rig.connector.abort();
        let mut got = Vec::new();
        let ended = timeout(SOON, stream.read_to_end(&mut got))
            .await
            .expect("the reader never ends");
        assert_eq!(ended.unwrap_err().kind(), io::ErrorKind::ConnectionAborted);
        assert_eq!(
            timeout(SOON, rig.server).await.unwrap().unwrap(),
            Ended::Closed
        );
        assert_eq!(
            rig.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::Gone
        );
        assert!(rig.mux.is_gone());
    }

    #[tokio::test]
    async fn the_33rd_stream_is_refused() {
        // The server doesn't ask for a 33rd...
        let mut rig = rig();
        let mut held = Vec::new();
        for _ in 0..MAX_STREAMS {
            held.push(rig.open("192.168.1.20", 8883).await);
        }
        assert_eq!(
            rig.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::TooMany
        );
        held.pop();
        held.push(rig.open("192.168.1.20", 8883).await);
        assert_eq!(
            rig.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::TooMany
        );

        // ...and a connector asked for one all the same refuses it.
        let (mut to_connector, from_server) = pipe(64);
        let (to_server, mut from_connector) = pipe(64);
        let (dialled, mut printers) = mpsc::unbounded_channel();
        let connector = tokio::spawn(Mux::connector(
            to_server,
            from_server,
            dialer(dialled, |_, _| None),
        ));
        for id in 1..=MAX_STREAMS as u32 + 1 {
            send(&mut to_connector, open_frame(id)).await;
        }
        let mut opened = Vec::new();
        let mut refused = Vec::new();
        for _ in 0..MAX_STREAMS + 1 {
            match next(&mut from_connector).await {
                Frame::Opened { id } => opened.push(id),
                Frame::Refused { id, code, reason } => refused.push((id, code, reason)),
                other => panic!("an unexpected {other:?}"),
            }
        }
        opened.sort_unstable();
        assert_eq!(opened, (1..=MAX_STREAMS as u32).collect::<Vec<_>>());
        assert_eq!(
            refused,
            vec![(
                MAX_STREAMS as u32 + 1,
                RefusalCode::TooMany,
                TOO_MANY.to_string()
            )]
        );

        // Closing one makes room; an id used before is refused.
        send(&mut to_connector, Frame::Close { id: 1 }).await;
        send(&mut to_connector, open_frame(40)).await;
        assert_eq!(next(&mut from_connector).await, Frame::Opened { id: 40 });
        send(&mut to_connector, open_frame(5)).await;
        assert!(matches!(
            next(&mut from_connector).await,
            Frame::Refused { id: 5, .. }
        ));
        assert!(!connector.is_finished());
        let mut dials = 0;
        while printers.try_recv().is_ok() {
            dials += 1;
        }
        assert_eq!(dials, MAX_STREAMS + 1);
    }

    #[tokio::test]
    async fn data_for_an_unknown_id_is_ignored() {
        let mut raw = raw_server();

        // (A stream the server never asked for is another matter: see
        // `a_frame_for_a_stream_never_asked_for_ends_the_tunnel`. A connector
        // ignores those too:
        // `a_connector_ignores_frames_for_a_stream_it_doesnt_have`.)
        let (id, mut stream) = raw.open().await;
        send(
            &mut raw.to_server,
            Frame::Data {
                id,
                bytes: b"abc".to_vec(),
            },
        )
        .await;
        assert_eq!(read_exactly(&mut stream, 3).await, b"abc");
        stream.write_all(b"xyz").await.unwrap();
        assert_eq!(
            next(&mut raw.from_server).await,
            Frame::Data {
                id,
                bytes: b"xyz".to_vec()
            }
        );

        // A stream that was, and is closed: frames for it are ignored too.
        drop(stream);
        assert_eq!(next(&mut raw.from_server).await, Frame::Close { id });
        for frame in [
            Frame::Data {
                id,
                bytes: vec![1; 1000],
            },
            Frame::Window { id, credit: 10 },
            Frame::Opened { id },
            Frame::Refused {
                id,
                code: RefusalCode::Other,
                reason: "late".into(),
            },
            Frame::Close { id },
        ] {
            send(&mut raw.to_server, frame).await;
        }
        let (second, _stream) = raw.open().await;
        assert_ne!(second, id, "an id is never used twice");
        assert!(!raw.server.is_finished());
    }

    #[tokio::test]
    async fn data_past_the_window_ends_the_tunnel() {
        let mut raw = raw_server();
        let (id, mut stream) = raw.open().await;

        // Exactly a window is fine, and nothing is granted while nobody reads.
        let chunk = 32 * 1024;
        for _ in 0..WINDOW / chunk {
            send(
                &mut raw.to_server,
                Frame::Data {
                    id,
                    bytes: vec![7; chunk],
                },
            )
            .await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!raw.server.is_finished());
        assert!(raw.from_server.0.lock().unwrap().queue.is_empty());
        // One byte more, and this connector isn't keeping to the protocol.
        send(&mut raw.to_server, Frame::Data { id, bytes: vec![7] }).await;
        let ended = timeout(SOON, raw.server).await.unwrap().unwrap();
        assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
        let mut got = Vec::new();
        assert!(stream.read_to_end(&mut got).await.is_err());
        assert_eq!(
            raw.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::Gone
        );
    }

    #[tokio::test]
    async fn the_window_comes_back_as_the_reader_reads() {
        let mut raw = raw_server();
        let (id, mut stream) = raw.open().await;

        // Ten windows' worth, sent only as fast as credit comes back: the
        // credit granted never passes what was read.
        let chunk = 32 * 1024;
        let mut credit = WINDOW;
        let mut read = 0;
        for _ in 0..10 * WINDOW / chunk {
            while credit < chunk {
                let Frame::Window {
                    id: of,
                    credit: more,
                } = next(&mut raw.from_server).await
                else {
                    panic!("not a window");
                };
                assert_eq!(of, id);
                credit += more as usize;
                assert!(credit <= WINDOW);
            }
            send(
                &mut raw.to_server,
                Frame::Data {
                    id,
                    bytes: vec![7; chunk],
                },
            )
            .await;
            credit -= chunk;
            read += read_exactly(&mut stream, chunk).await.len();
        }
        assert_eq!(read, 10 * WINDOW);

        // The other way: the server writes no more than a window until it is
        // given more, and a grant past a window ends the tunnel.
        let writing = tokio::spawn(async move {
            let wrote = stream.write_all(&vec![1; 2 * WINDOW]).await;
            (stream, wrote)
        });
        let mut got = 0;
        while got < WINDOW {
            match next(&mut raw.from_server).await {
                Frame::Data { bytes, .. } => got += bytes.len(),
                Frame::Window { .. } => {}
                other => panic!("an unexpected {other:?}"),
            }
        }
        assert_eq!(got, WINDOW);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!writing.is_finished());
        send(&mut raw.to_server, Frame::Window { id, credit: 1000 }).await;
        let mut more = 0;
        while more < 1000 {
            match next(&mut raw.from_server).await {
                Frame::Data { bytes, .. } => more += bytes.len(),
                Frame::Window { .. } => {}
                other => panic!("an unexpected {other:?}"),
            }
        }
        assert_eq!(more, 1000);
        send(
            &mut raw.to_server,
            Frame::Window {
                id,
                credit: INITIAL_CREDIT + 1,
            },
        )
        .await;
        let ended = timeout(SOON, raw.server).await.unwrap().unwrap();
        assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
        let (_stream, wrote) = timeout(SOON, writing).await.unwrap().unwrap();
        assert!(wrote.is_err());
    }

    #[tokio::test]
    async fn a_frame_that_isnt_one_ends_the_tunnel() {
        for bad in [
            vec![],
            vec![200, 1, 2],
            vec![7; MAX_FRAME + 1],
            // Frames only the other side sends.
            open_frame(1).encode(),
            Frame::Hello(hello()).encode(),
            Frame::Welcome { protocol: 1 }.encode(),
        ] {
            let mut raw = raw_server();
            raw.to_server.send(bad).await.unwrap();
            let ended = timeout(SOON, raw.server).await.unwrap().unwrap();
            assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
        }
        // And for the connector.
        for bad in [
            vec![200],
            Frame::Opened { id: 1 }.encode(),
            Frame::List { entries: vec![] }.encode(),
        ] {
            let (mut to_connector, from_server) = pipe(64);
            let (to_server, _from_connector) = pipe(64);
            let (dialled, _printers) = mpsc::unbounded_channel();
            let connector = tokio::spawn(Mux::connector(
                to_server,
                from_server,
                dialer(dialled, |_, _| None),
            ));
            to_connector.send(bad).await.unwrap();
            let ended = timeout(SOON, connector).await.unwrap().unwrap();
            assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
        }
    }

    #[tokio::test]
    async fn the_list_updates() {
        let rig = rig();
        let mut list = rig.mux.list();
        assert!(list.borrow().is_empty());

        let x1c = ListEntry {
            kind: "bambu".into(),
            host: "192.168.1.20".into(),
            name: Some("Garage X1C".into()),
            serial: Some("00M00A123456789".into()),
            model: Some("X1C".into()),
            ports: vec![8883, 990],
        };
        rig.lists.set(vec![x1c.clone()]);
        timeout(SOON, list.changed()).await.unwrap().unwrap();
        assert_eq!(*list.borrow_and_update(), vec![x1c.clone()]);

        let voron = ListEntry {
            kind: "moonraker".into(),
            host: "voron.local".into(),
            name: None,
            serial: None,
            model: None,
            ports: vec![7125],
        };
        rig.lists.set(vec![x1c.clone(), voron.clone()]);
        timeout(SOON, list.changed()).await.unwrap().unwrap();
        assert_eq!(*list.borrow_and_update(), vec![x1c, voron]);

        rig.lists.set(vec![]);
        timeout(SOON, list.changed()).await.unwrap().unwrap();
        assert!(list.borrow().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_open_with_no_answer_times_out() {
        let mut raw = raw_server();
        let before = tokio::time::Instant::now();
        assert_eq!(
            raw.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::Timeout
        );
        assert_eq!(before.elapsed(), OPEN_TIMEOUT);
        // The connector is told to stop trying, and the slot is free again.
        let Frame::Open { id, .. } = next(&mut raw.from_server).await else {
            panic!("not an open");
        };
        assert_eq!(next(&mut raw.from_server).await, Frame::Close { id });
        assert!(!raw.server.is_finished());
    }

    #[tokio::test]
    async fn a_close_stops_a_dial_in_progress() {
        let (mut to_connector, from_server) = pipe(64);
        let (to_server, from_connector) = pipe(64);
        let (started, mut starts) = mpsc::unbounded_channel();
        // A dial that never ends, and says when it was dropped.
        struct Dropped(mpsc::UnboundedSender<&'static str>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                let _ = self.0.send("dropped");
            }
        }
        let connector = tokio::spawn(Mux::connector(to_server, from_server, move |_, _| {
            let started = started.clone();
            async move {
                let _guard = Dropped(started.clone());
                let _ = started.send("started");
                std::future::pending::<Result<BoxIo, Refusal>>().await
            }
        }));
        send(&mut to_connector, open_frame(1)).await;
        assert_eq!(timeout(SOON, starts.recv()).await.unwrap(), Some("started"));
        send(&mut to_connector, Frame::Close { id: 1 }).await;
        assert_eq!(timeout(SOON, starts.recv()).await.unwrap(), Some("dropped"));
        // Nothing is said about a stream the server gave up on.
        send(&mut to_connector, open_frame(2)).await;
        assert_eq!(timeout(SOON, starts.recv()).await.unwrap(), Some("started"));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(from_connector.0.lock().unwrap().queue.is_empty());
        assert!(!connector.is_finished());
    }

    #[tokio::test]
    async fn closing_the_mux_ends_everything() {
        let mut rig = rig();
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        rig.mux.close();
        assert_eq!(
            timeout(SOON, rig.server).await.unwrap().unwrap(),
            Ended::Stopped
        );
        assert_eq!(
            timeout(SOON, rig.connector).await.unwrap().unwrap(),
            Ended::Closed
        );
        assert_eq!(
            rig.mux.open("192.168.1.20", 8883).await.unwrap_err(),
            OpenError::Gone
        );
        assert!(stream.write_all(b"x").await.is_err());
        // The connector let go of the printer.
        let mut rest = Vec::new();
        timeout(SOON, printer.read_to_end(&mut rest))
            .await
            .expect("the printer's reader never ends")
            .unwrap();
    }

    #[tokio::test]
    async fn the_handshake_checks_the_protocol() {
        // Both ends agree.
        let (mut to_connector, mut from_server) = pipe(4);
        let (mut to_server, mut from_connector) = pipe(4);
        let (accepted, greeted) = tokio::join!(
            accept(&mut to_connector, &mut from_connector),
            greet(&mut to_server, &mut from_server, hello()),
        );
        assert_eq!(accepted, Ok(hello()));
        assert_eq!(greeted, Ok(()));

        // A connector from the future: refused, and not welcomed.
        let (mut to_connector, from_server) = pipe(4);
        let (mut to_server, mut from_connector) = pipe(4);
        send(
            &mut to_server,
            Frame::Hello(Hello {
                protocol: 2,
                ..hello()
            }),
        )
        .await;
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Protocol(2))
        );
        assert!(from_server.0.lock().unwrap().queue.is_empty());

        // Anything but a hello first.
        send(&mut to_server, Frame::Close { id: 1 }).await;
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Unexpected)
        );
        to_server.send(vec![1, 2]).await.unwrap();
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Unexpected)
        );
        drop(to_server);
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Closed)
        );

        // A server that welcomes with another version.
        let (mut to_connector, mut from_server) = pipe(4);
        let (mut to_server, _from_connector) = pipe(4);
        send(&mut to_connector, Frame::Welcome { protocol: 3 }).await;
        assert_eq!(
            greet(&mut to_server, &mut from_server, hello()).await,
            Err(Handshake::Protocol(3))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_handshake_times_out() {
        let (mut to_connector, _from_server) = pipe(4);
        let (_to_server, mut from_connector) = pipe(4);
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Timeout)
        );
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn many_streams_at_once_keep_their_bytes_apart() {
        let mut rig = rig();
        let mut running = Vec::new();
        for n in 0..MAX_STREAMS as u8 {
            let (stream, printer) = rig.open("192.168.1.20", 8000 + u16::from(n)).await;
            // The printer sends back whatever it gets.
            tokio::spawn(async move {
                let (mut read, mut write) = tokio::io::split(printer);
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
            running.push(tokio::spawn(async move {
                // Sizes on both sides of a frame and of a window.
                let len = [1, 1000, MAX_DATA + 1, WINDOW - 1, WINDOW + 7, MIB][usize::from(n) % 6];
                let sent = pattern(len, n);
                let (mut read, mut write) = tokio::io::split(stream);
                let (_, got) = tokio::join!(
                    async { write.write_all(&sent).await.unwrap() },
                    read_exactly(&mut read, len),
                );
                assert!(got == sent, "stream {n} got another's bytes");
            }));
        }
        for stream in running {
            timeout(SOON, stream)
                .await
                .expect("a stream hangs")
                .unwrap();
        }
        assert!(!rig.server.is_finished() && !rig.connector.is_finished());
    }
    /// What the server wrote before it closed reaches the printer whole,
    /// even when the printer says something before it reads.
    async fn upload_then(close: impl AsyncFnOnce(Stream), chatter: bool) {
        let mut rig = rig();
        let (mut stream, mut printer) = rig.open("192.168.1.20", 990).await;
        let sent = pattern(200 * 1024, 7);
        stream.write_all(&sent).await.unwrap();
        close(stream).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        if chatter {
            // A TLS record, a status line: anything, before reading.
            printer.write_all(b"x").await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut got = Vec::new();
        timeout(SOON, printer.read_to_end(&mut got))
            .await
            .expect("the printer's reader never ends")
            .unwrap();
        assert_eq!(got.len(), sent.len(), "the printer got only a part");
        assert!(got == sent);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bytes_written_before_a_shutdown_all_reach_the_printer() {
        let shut = async |mut stream: Stream| {
            timeout(SOON, stream.shutdown()).await.unwrap().unwrap();
        };
        upload_then(shut, false).await;
        upload_then(shut, true).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bytes_written_before_a_drop_all_reach_the_printer() {
        upload_then(async |stream: Stream| drop(stream), false).await;
        upload_then(async |stream: Stream| drop(stream), true).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_shutdown_wakes_a_reader_of_the_same_stream() {
        let mut rig = rig();
        let (stream, _printer) = rig.open("192.168.1.20", 8883).await;
        let (mut read, mut write) = tokio::io::split(stream);
        let reader = tokio::spawn(async move {
            let mut byte = [0u8; 1];
            read.read(&mut byte).await
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!reader.is_finished());
        write.shutdown().await.unwrap();
        let read = timeout(SOON, reader)
            .await
            .expect("the reader was never woken")
            .unwrap();
        assert_eq!(read.unwrap(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_printer_that_stops_reading_is_let_go_of() {
        // The server closed, and the printer never takes what is left for it:
        // the connector gives up after a while, and the slot is free again.
        let mut rig = rig();
        let (mut stream, printer) = rig.open("192.168.1.20", 990).await;
        stream.write_all(&pattern(100_000, 1)).await.unwrap();
        stream.shutdown().await.unwrap();
        let (mut printer_read, mut printer_write) = tokio::io::split(printer);
        // The connector's end of the printer goes: writing to it fails.
        tokio::time::sleep(DRAIN_TIMEOUT + Duration::from_secs(1)).await;
        assert!(printer_write.write_all(b"x").await.is_err());
        let mut rest = Vec::new();
        printer_read.read_to_end(&mut rest).await.unwrap();
        assert!(rest.len() < 100_000);
    }

    #[tokio::test]
    async fn an_open_that_is_dropped_closes_its_stream() {
        let mut raw = raw_server();
        let mux = raw.mux.clone();
        let opening = tokio::spawn(async move { mux.open("192.168.1.20", 8883).await });
        let Frame::Open { id, .. } = next(&mut raw.from_server).await else {
            panic!("not an open");
        };
        opening.abort();
        assert_eq!(next(&mut raw.from_server).await, Frame::Close { id });
        // The connector's late answer is for nobody, and nothing is kept of it.
        send(&mut raw.to_server, Frame::Opened { id }).await;
        send(
            &mut raw.to_server,
            Frame::Data {
                id,
                bytes: vec![1; 100],
            },
        )
        .await;
        let mut held = Vec::new();
        for _ in 0..MAX_STREAMS {
            held.push(raw.open().await);
        }
        assert!(!raw.server.is_finished());
    }

    /// A stream that is dropped is closed there and then: its `Close` is
    /// in the queue before anything asked for afterwards, so the connector
    /// hears of the end of one stream before the start of the next and
    /// never counts both. Whoever wants that order has to drop the stream
    /// itself first, and not leave it to a task that is only being stopped.
    #[tokio::test]
    async fn a_dropped_streams_close_goes_before_the_next_open() {
        let mut raw = raw_server();
        for _ in 0..3 {
            let (id, stream) = raw.open().await;
            // Nothing runs between the drop and the next open.
            drop(stream);
            let (next_id, next_stream) = {
                let mux = raw.mux.clone();
                let opening = tokio::spawn(async move { mux.open("192.168.1.20", 8883).await });
                assert_eq!(next(&mut raw.from_server).await, Frame::Close { id });
                let Frame::Open { id: next_id, .. } = next(&mut raw.from_server).await else {
                    panic!("not an open");
                };
                send(&mut raw.to_server, Frame::Opened { id: next_id }).await;
                (
                    next_id,
                    timeout(SOON, opening).await.unwrap().unwrap().unwrap(),
                )
            };
            assert!(next_id > id);
            drop(next_stream);
            assert_eq!(
                next(&mut raw.from_server).await,
                Frame::Close { id: next_id }
            );
        }
    }

    #[tokio::test]
    async fn an_answer_for_a_stream_already_open_is_ignored() {
        let mut raw = raw_server();
        let (id, mut stream) = raw.open().await;
        send(&mut raw.to_server, Frame::Opened { id }).await;
        send(
            &mut raw.to_server,
            Frame::Refused {
                id,
                code: RefusalCode::Other,
                reason: "too late".into(),
            },
        )
        .await;
        send(
            &mut raw.to_server,
            Frame::Data {
                id,
                bytes: b"still".to_vec(),
            },
        )
        .await;
        assert_eq!(read_exactly(&mut stream, 5).await, b"still");
        stream.write_all(b"open").await.unwrap();
        assert_eq!(
            next(&mut raw.from_server).await,
            Frame::Data {
                id,
                bytes: b"open".to_vec()
            }
        );
        assert!(!raw.server.is_finished());
    }

    #[tokio::test]
    async fn a_frame_for_a_stream_never_asked_for_ends_the_tunnel() {
        for frame in [
            Frame::Data {
                id: 2,
                bytes: vec![1],
            },
            Frame::Window { id: 2, credit: 1 },
            Frame::Opened { id: 2 },
            Frame::Refused {
                id: 2,
                code: RefusalCode::Other,
                reason: "no".into(),
            },
            Frame::Close { id: 2 },
        ] {
            let mut raw = raw_server();
            let (id, _stream) = raw.open().await;
            assert_eq!(id, 1);
            send(&mut raw.to_server, frame).await;
            let ended = timeout(SOON, raw.server).await.unwrap().unwrap();
            assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
        }
    }

    #[tokio::test]
    async fn a_connector_ignores_frames_for_a_stream_it_doesnt_have() {
        let (mut to_connector, from_server) = pipe(64);
        let (to_server, mut from_connector) = pipe(64);
        let (dialled, mut printers) = mpsc::unbounded_channel();
        let connector = tokio::spawn(Mux::connector(
            to_server,
            from_server,
            dialer(dialled, |_, _| None),
        ));
        for frame in [
            Frame::Data {
                id: 9,
                bytes: vec![1; 1000],
            },
            Frame::Window { id: 9, credit: 5 },
            Frame::Close { id: 9 },
        ] {
            send(&mut to_connector, frame).await;
        }
        send(&mut to_connector, open_frame(1)).await;
        assert_eq!(next(&mut from_connector).await, Frame::Opened { id: 1 });
        let (_, _, mut printer) = printers.recv().await.unwrap();
        send(
            &mut to_connector,
            Frame::Data {
                id: 1,
                bytes: b"abc".to_vec(),
            },
        )
        .await;
        assert_eq!(read_exactly(&mut printer, 3).await, b"abc");
        assert!(!connector.is_finished());
    }

    #[tokio::test]
    async fn a_server_that_cant_send_stops_opening() {
        // Nobody reads what the server sends. Streams the connector answers
        // early for are opened and dropped, so an `Open` and a `Close` wait
        // for each: at some point no more are started.
        let (to_connector, _from_server) = pipe(1);
        let (mut to_server, from_connector) = pipe(64);
        let (mux, server) = Mux::server(to_connector, from_connector, hello());
        let server = tokio::spawn(server);
        let mut opened = 0;
        let refused = loop {
            let id = opened + 1;
            let (stream, ()) = tokio::join!(mux.open("192.168.1.20", 8883), async {
                send(&mut to_server, Frame::Opened { id }).await;
            });
            match stream {
                Ok(stream) => drop(stream),
                Err(refused) => break refused,
            }
            opened += 1;
            assert!(opened < 1000, "nothing stops it");
        };
        assert_eq!(refused, OpenError::TooMany);
        // Not for the streams in use: there are none.
        assert!(opened as usize > MAX_STREAMS && (opened as usize) <= QUEUE_FULL);
        assert!(!server.is_finished());
    }

    #[tokio::test]
    async fn a_connector_that_cant_send_ends_the_tunnel() {
        // The server asks and asks, and never reads the answers.
        let (mut to_connector, from_server) = pipe(64);
        let (to_server, _from_connector) = pipe(1);
        let connector = tokio::spawn(Mux::connector(to_server, from_server, |_, _| async {
            Err::<BoxIo, _>(Refusal::other("no"))
        }));
        for id in 1..=QUEUE_LIMIT as u32 + 100 {
            if to_connector.send(open_frame(id).encode()).await.is_err() {
                break;
            }
        }
        let ended = timeout(SOON, connector).await.unwrap().unwrap();
        assert!(matches!(ended, Ended::Protocol(_)), "{ended:?}");
    }

    #[tokio::test]
    async fn a_server_has_no_list_to_send() {
        let mut rig = rig();
        // The server's driver gives the handle too; it does nothing there.
        let (to_connector, mut from_server) = pipe(4);
        let (_to_server, from_connector) = pipe(4);
        let (_mux, server) = Mux::server(to_connector, from_connector, hello());
        server.lists().set(vec![]);
        let server = tokio::spawn(server);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(from_server.0.lock().unwrap().queue.is_empty());
        assert!(!server.is_finished());
        // And the tunnel beside it is as it was.
        let (mut stream, mut printer) = rig.open("192.168.1.20", 8883).await;
        stream.write_all(b"ok").await.unwrap();
        assert_eq!(read_exactly(&mut printer, 2).await, b"ok");
        let _ = &mut from_server;
    }

    #[tokio::test]
    async fn a_newer_hello_is_told_to_update_whatever_its_shape() {
        // A later protocol may lay its hello out another way: the first
        // three bytes still say which protocol it is.
        for hello in [vec![1, 0, 2], vec![1, 0, 7, 9, 9, 9, 9], {
            let mut longer = Frame::Hello(Hello {
                protocol: 3,
                ..hello()
            })
            .encode();
            longer.extend_from_slice(b"more");
            longer
        }] {
            let (mut to_connector, _from_server) = pipe(4);
            let (mut to_server, mut from_connector) = pipe(4);
            let protocol = u16::from_be_bytes([hello[1], hello[2]]);
            to_server.send(hello).await.unwrap();
            assert_eq!(
                accept(&mut to_connector, &mut from_connector).await,
                Err(Handshake::Protocol(protocol))
            );
        }
        // The same for a welcome.
        let (mut to_connector, mut from_server) = pipe(4);
        let (mut to_server, _from_connector) = pipe(4);
        to_connector.send(vec![2, 0, 4, 1, 1]).await.unwrap();
        assert_eq!(
            greet(&mut to_server, &mut from_server, hello()).await,
            Err(Handshake::Protocol(4))
        );
        // This protocol's own hello must still be whole.
        let (mut to_connector, _from_server) = pipe(4);
        let (mut to_server, mut from_connector) = pipe(4);
        to_server.send(vec![1, 0, 1]).await.unwrap();
        assert_eq!(
            accept(&mut to_connector, &mut from_connector).await,
            Err(Handshake::Unexpected)
        );
    }
}
