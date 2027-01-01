//! The Rollcall Connectors' tunnel: the one address a paired Rollcall Connector
//! connects to, with its key, and keeps a WebSocket open on. Rollcall reaches
//! the printers on the Rollcall Connector's network through it
//! ([`crate::tunnel`]); who is connected is kept in [`crate::connectors`].
//!
//! The protocol knows nothing of WebSockets, so this is also where the two meet:
//! one frame is one binary message, anything else a Rollcall Connector sends is
//! passed over, a ping goes out every 20 seconds, and a Rollcall Connector that
//! hasn't been heard from for 60 is gone.

use super::connectors::tell;
use crate::openapi::area;
use crate::{
    AppState, auth,
    connectors::{Greeting, Why},
    db::now,
    error::{AppError, AppResult},
    models::Connector,
    ratelimit::{Limiter, bucket, too_many},
    repo::connectors,
    site::Caller,
    tunnel::{
        NEEDS_UPDATE, REMOVED,
        frame::{Hello, MAX_FRAME},
        mux::{Ended, Handshake, Mux, accept},
    },
};
use axum::{
    Extension,
    extract::{
        State,
        ws::{
            CloseFrame, Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection,
        },
    },
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use futures_util::{Sink, Stream};
use std::{
    future::{Future, poll_fn},
    net::IpAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::Duration,
};
use tokio::time::{Instant, Interval, MissedTickBehavior, Sleep};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};

/// What a key that opens no tunnel is told.
pub(super) const NO_KEY: &str =
    "This isn't the key of a Rollcall Connector Rollcall knows. Pair it again.";
/// How long closing a tunnel's WebSocket may take: sending the close, and
/// then the Rollcall Connector's own.
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// How long a connection that can't be read any more is kept after the
/// close was sent, for the Rollcall Connector to read it.
const LINGER: Duration = Duration::from_millis(500);
/// The most a tunnel's WebSocket holds back before it stops taking
/// frames to send: the mux then waits, which is what keeps one slow
/// Rollcall Connector from filling Rollcall's memory.
const WRITE_BUFFER: usize = MAX_FRAME;

// WebSocket close codes (RFC 6455, section 7.4.1).
const CLOSE_NORMAL: u16 = 1000;
const CLOSE_GOING_AWAY: u16 = 1001;
const CLOSE_PROTOCOL: u16 = 1002;
const CLOSE_POLICY: u16 = 1008;
const CLOSE_TOO_LARGE: u16 = 1009;
const CLOSE_ERROR: u16 = 1011;
const CLOSE_RESTART: u16 = 1012;

/// The address a Rollcall Connector connects to. It is outside the sign-in: a
/// Rollcall Connector's key is no account's.
pub fn public_routes() -> OpenApiRouter<AppState> {
    let limits = Limits {
        wrong_keys: Arc::new(Limiter::new(WRONG_KEYS, WRONG_KEYS_WINDOW)),
        said: Arc::new(Limiter::new(1, Duration::from_secs(60))),
        refused: Arc::new(Limiter::new(1, Duration::from_secs(60))),
        connects: Arc::new(Limiter::new(CONNECTS, CONNECTS_WINDOW)),
    };
    area(
        "Rollcall Connectors",
        OpenApiRouter::default().routes(routes!(tunnel).layer(Extension(limits))),
    )
}

/// Wrong keys an address gets in `WRONG_KEYS_WINDOW`: what a wrong pairing
/// code gets.
pub const WRONG_KEYS: u32 = super::connectors::PAIRING_FAILURES;
pub const WRONG_KEYS_WINDOW: Duration = super::connectors::PAIRING_WINDOW;
/// How often one Rollcall Connector may open its tunnel in `CONNECTS_WINDOW`.
/// One that loses its connection comes back a few times a minute at most; one
/// that comes more often is broken, and each time costs a write and tells every
/// open page.
pub const CONNECTS: u32 = 10;
pub const CONNECTS_WINDOW: Duration = Duration::from_secs(60);

pub(super) const TOO_MANY_KEYS: &str = "Too many wrong Rollcall Connector keys. Try again later.";
const TOO_MANY_CONNECTS: &str =
    "Too many connections from this Rollcall Connector. Try again in a minute.";

/// What the tunnel's address counts. Each router gets its own counts.
#[derive(Clone)]
struct Limits {
    /// Wrong keys, for each address.
    wrong_keys: Arc<Limiter<IpAddr>>,
    /// Log lines about a wrong key, for each address.
    said: Arc<Limiter<IpAddr>>,
    /// Log lines about a Rollcall Connector that is told to wait, for each
    /// Rollcall Connector.
    refused: Arc<Limiter<uuid::Uuid>>,
    /// Tunnels opened, for each Rollcall Connector.
    connects: Arc<Limiter<uuid::Uuid>>,
}

/// `GET /api/connector/tunnel`: a paired Rollcall Connector opens its tunnel.
#[utoipa::path(
    get,
    path = "/connector/tunnel",
    summary = "A Rollcall Connector's tunnel",
    description = "Called by the Rollcall Connector program, not by a person. A paired Rollcall \
                   Connector opens a WebSocket here and keeps it open: Rollcall reaches the \
                   printers on the Rollcall Connector's list through it. It needs the Rollcall \
                   Connector's key as `Authorization: Bearer rch_...` and nothing else: no \
                   session and no API token opens it, and the key is never taken from the \
                   address or a cookie. The messages are binary frames of the tunnel's protocol \
                   (version 1), of at most 64 KiB each. The Rollcall Connector says hello \
                   first; one that speaks another version is closed with code `1002` and \"This \
                   Rollcall Connector needs an update.\" Rollcall sends a ping every 20 \
                   seconds, and a Rollcall Connector it hears nothing from for 60 seconds is \
                   taken as gone. A Rollcall Connector has one tunnel: when it connects again, \
                   the older one is closed (`1008`), and it may connect 10 times a minute. \
                   Removing the Rollcall Connector closes it too (`1008`); a restored backup \
                   closes it with `1012`, and Rollcall stopping with `1001`, after which the \
                   Rollcall Connector connects again.",
    responses(
        (status = 101, description = "The WebSocket is open."),
        (status = 400, description = "Not a WebSocket request.", body = crate::openapi::ApiError),
        (status = 401, description = "No key, or not the key of a paired Rollcall Connector.", body = crate::openapi::ApiError),
        (status = 429, description = "Too many wrong keys from this address (a right key is never held up by them), or this Rollcall Connector connects too often: more than 10 times a minute, or with 2 connections open that haven't said hello. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
    security(("connector" = [])),
)]
async fn tunnel(
    State(s): State<AppState>,
    caller: Caller,
    Extension(limits): Extension<Limits>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> AppResult<Response> {
    let ip = bucket(caller.ip);
    // The key first: without one, nothing is said about anything else. A
    // right key is never held up by wrong ones from its address: a connector
    // that was removed and left running on the same network, or another
    // customer behind the same address, must not lock a working one out.
    let now = std::time::Instant::now();
    let key = auth::bearer_token(&headers).unwrap_or_default();
    let Some(connector) = auth::connector_key(&s.pool, key).await? else {
        // Said at most once a minute for an address, so one that keeps
        // trying can't fill the log.
        if limits.said.take(ip, now).is_ok() {
            tracing::warn!(%ip, "a Rollcall Connector's tunnel was asked for without the key of a paired Rollcall Connector");
        }
        return match limits.wrong_keys.take(ip, now) {
            Ok(()) => Err(AppError::Unauthorized(NO_KEY.into())),
            Err(wait) => Ok(too_many(wait, TOO_MANY_KEYS)),
        };
    };
    let key_hash = auth::hash_secret(key);
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(not_one) => return Ok(not_one.into_response()),
    };
    // A key is good for one tunnel, not for any number of connections:
    // only so many may be open that haven't said hello, and a connector may
    // only come so often.
    // Either refusal is said at most once a minute for a connector: one that
    // keeps trying, whatever it is told, can't fill the log.
    let Some(greeting) = s.connectors.greet(connector.id) else {
        if limits.refused.take(connector.id, now).is_ok() {
            tracing::warn!(
                connector = %connector.id,
                %ip,
                "a Rollcall Connector has too many connections open that haven't said hello"
            );
        }
        return Ok(too_many(Duration::from_secs(10), TOO_MANY_CONNECTS));
    };
    if let Err(wait) = limits.connects.take(connector.id, now) {
        if limits.refused.take(connector.id, now).is_ok() {
            tracing::warn!(connector = %connector.id, %ip, "a Rollcall Connector connects too often");
        }
        return Ok(too_many(wait, TOO_MANY_CONNECTS));
    }
    Ok(upgrade
        // A message over the limit is refused as it starts to arrive,
        // before any of it is kept.
        .max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .write_buffer_size(WRITE_BUFFER)
        .max_write_buffer_size(4 * WRITE_BUFFER)
        .on_upgrade(move |socket| run(s, connector, key_hash, greeting, socket)))
}

/// How a tunnel ended.
enum End {
    /// Rollcall ended it.
    Ours(Why),
    /// The Rollcall Connector did, or the connection.
    Theirs(Ended),
    /// The Rollcall Connector's key was taken away while it connected.
    NoKey,
    /// The key couldn't be looked up again.
    Failed,
}

impl End {
    /// The WebSocket close code and text the Rollcall Connector gets.
    fn close(&self) -> (u16, &'static str) {
        match self {
            Self::Ours(Why::Removed) | Self::NoKey => (CLOSE_POLICY, REMOVED),
            Self::Ours(Why::Replaced) => (
                CLOSE_POLICY,
                "This Rollcall Connector connected to Rollcall again, from here or somewhere else.",
            ),
            Self::Ours(Why::Restored) => {
                (CLOSE_RESTART, "Rollcall restored a backup. Connect again.")
            }
            Self::Ours(Why::Stopping) => (CLOSE_GOING_AWAY, STOPPING),
            Self::Theirs(Ended::Closed | Ended::Stopped) => (CLOSE_NORMAL, ""),
            Self::Theirs(Ended::Failed(e)) if e == TOO_LARGE => (
                CLOSE_TOO_LARGE,
                "A message was larger than the tunnel takes.",
            ),
            Self::Theirs(Ended::Failed(_)) => (CLOSE_GOING_AWAY, "The connection was lost."),
            Self::Theirs(Ended::Protocol(_)) => (
                CLOSE_PROTOCOL,
                "The Rollcall Connector sent something the tunnel's protocol doesn't have.",
            ),
            Self::Failed => (
                CLOSE_ERROR,
                "Rollcall couldn't check the Rollcall Connector's key.",
            ),
        }
    }
}

const STOPPING: &str = "Rollcall is stopping. Connect again in a moment.";

/// One Rollcall Connector's tunnel, from the open WebSocket to its end.
async fn run(
    s: AppState,
    connector: Connector,
    key_hash: Vec<u8>,
    greeting: Greeting,
    socket: WebSocket,
) {
    let id = connector.id;
    let (ping, silence) = s.connectors.patience();
    let (mut out, mut incoming) = channel(socket, ping, silence);
    let said_hello = accept(&mut out, &mut incoming).await;
    // It said hello or it didn't: either way it no longer waits to.
    drop(greeting);
    let hello = match said_hello {
        Ok(hello) => hello,
        Err(Handshake::Protocol(theirs)) => {
            tracing::info!(connector = %id, protocol = theirs, "a Rollcall Connector speaks a version of the tunnel's protocol this Rollcall doesn't: it needs an update");
            out.close(CLOSE_PROTOCOL, NEEDS_UPDATE).await;
            return;
        }
        Err(e) => {
            tracing::debug!(connector = %id, "a Rollcall Connector connected and didn't say hello: {e}");
            out.close(CLOSE_PROTOCOL, "The Rollcall Connector didn't say hello.")
                .await;
            return;
        }
    };

    let (mux, mut driver) = Mux::server(out, incoming, hello.clone());
    let Some(mut place) = s.connectors.enter(id, &connector.name, mux.clone()) else {
        let (out, _) = driver.into_inner();
        out.close(CLOSE_GOING_AWAY, STOPPING).await;
        return;
    };
    // The key was good when the request came. If the connector was removed or
    // a backup restored since, that may have been before this tunnel was
    // there to close: so the key is looked at once more now that it is.
    let end = match connectors::by_key(&s.pool, &key_hash).await {
        Ok(Some(now)) if now.id == id => {
            s.connectors.renamed(id, &now.name);
            // A connector that was connected already and says the same about
            // itself only changed tunnels: nothing is written, nobody told.
            // Kept and told beside the tunnel, which runs from here on:
            // whoever opens a connection through it doesn't wait for that.
            if place.news {
                let (s, hello) = (s.clone(), hello.clone());
                tokio::spawn(async move { greeted(&s, id, &hello).await });
            }
            let mut list = mux.list();
            loop {
                tokio::select! {
                    biased;
                    why = &mut place.ended => break match why {
                        Ok(why) => End::Ours(why),
                        Err(_) => End::Theirs(Ended::Stopped),
                    },
                    ended = &mut driver => break End::Theirs(ended),
                    Ok(()) = list.changed() => {
                        // A connector may send its list as often as it likes:
                        // only one that differs is kept and wakes anyone.
                        let entries = list.borrow_and_update().clone();
                        if place.listed(&entries) {
                            tracing::debug!(connector = %id, sent = entries.len(), "a Rollcall Connector's list of printers changed");
                        }
                    }
                }
            }
        }
        Ok(_) => End::NoKey,
        Err(e) => {
            tracing::warn!(connector = %id, "a Rollcall Connector's key couldn't be checked again: {e}");
            End::Failed
        }
    };
    // The tunnel could be ended from the moment it was on the list, so
    // that may have happened during the lookup. A restore can end it and
    // take its key: the reason it was ended with is the one that counts.
    let end = match end {
        End::NoKey | End::Failed => place.ended.try_recv().map_or(end, End::Ours),
        end => end,
    };

    // Off the list first, so nothing waits for the goodbye to know.
    place.leave();
    match &end {
        End::Theirs(ended) => {
            tracing::info!(connector = %id, "a Rollcall Connector's connection ended: {}", said(ended));
            // When it was last heard from.
            noted(&s, id, &hello).await;
            tell(&s, None).await;
        }
        End::Ours(Why::Restored) => {
            tracing::info!(connector = %id, "a Rollcall Connector's connection was closed: a backup was restored");
            tell(&s, None).await;
        }
        End::Ours(Why::Stopping) => {
            tracing::info!(connector = %id, "a Rollcall Connector's connection was closed: Rollcall is stopping");
            // It was here until now. Nobody needs telling: the pages go too.
            noted(&s, id, &hello).await;
        }
        // Whoever removed it tells the pages, and so does the tunnel that
        // replaced it.
        End::Ours(why) => {
            tracing::info!(connector = %id, "a Rollcall Connector's connection was closed: {why:?}");
        }
        End::NoKey => {
            tracing::info!(connector = %id, "a Rollcall Connector's key was taken away as it connected");
        }
        // It may have taken the place of a tunnel that worked, which said
        // nothing as it went.
        End::Failed => tell(&s, None).await,
    }
    let (code, text) = end.close();
    let (out, _) = driver.into_inner();
    out.close(code, text).await;
    drop(place);
}

/// A Rollcall Connector is connected: what it said it is is kept, and the open
/// pages are told.
async fn greeted(s: &AppState, id: uuid::Uuid, hello: &Hello) {
    noted(s, id, hello).await;
    tracing::info!(
        connector = %id,
        platform = %hello.platform,
        version = %hello.version,
        "a Rollcall Connector connected"
    );
    tell(s, None).await;
}

/// Keeps what the Rollcall Connector said it is, and that it was heard from now.
async fn noted(s: &AppState, id: uuid::Uuid, hello: &Hello) {
    let protocol = i32::from(hello.protocol);
    if let Err(e) = connectors::seen(
        &s.pool,
        id,
        &hello.platform,
        &hello.version,
        protocol,
        now(),
    )
    .await
    {
        tracing::warn!(connector = %id, "that a Rollcall Connector was here wasn't kept: {e}");
    }
}

/// How a tunnel ended, for the log.
fn said(ended: &Ended) -> String {
    match ended {
        Ended::Closed => "the Rollcall Connector closed it".into(),
        Ended::Stopped => "it was stopped".into(),
        Ended::Failed(e) => e.clone(),
        Ended::Protocol(e) => format!("the Rollcall Connector broke the protocol: {e}"),
    }
}

// --- The WebSocket, as the tunnel's channel ----------------------------------

/// What the Rollcall Connector is told nothing more is heard of: the tunnel
/// ends.
const SILENT: &str = "nothing was heard from the Rollcall Connector for too long";

/// What the tunnel ends with when the Rollcall Connector sent a message over the
/// socket's limit.
const TOO_LARGE: &str = "the Rollcall Connector sent a message larger than a frame can be";

/// Whether the socket refused a message for its size. axum hands on
/// tungstenite's error without its type, so this goes by what it says.
fn too_large(e: &axum::Error) -> bool {
    let said = e.to_string();
    said.contains("Space limit exceeded") || said.contains("too long")
}

/// The WebSocket both ends of the channel share. Only the tunnel's one
/// task uses it, so the lock is never waited for.
struct Socket {
    socket: WebSocket,
    /// When the next ping goes out.
    ping: Interval,
    /// A ping is due and hasn't been handed to the socket yet.
    ping_due: bool,
    /// A ping was handed to the socket and isn't flushed yet.
    unflushed: bool,
    /// Ends when nothing was heard for `silence`.
    quiet: Pin<Box<Sleep>>,
    silence: Duration,
}

type Shared = Arc<Mutex<Socket>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Socket> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The channel's sending end: each frame goes out as one binary message. It
/// takes a frame only when the socket does, so a Rollcall Connector that reads
/// slowly holds the mux back instead of filling a queue.
struct Outgoing(Shared);

/// The channel's receiving end: the binary messages, each one frame. Anything
/// else is passed over. It also keeps the connection honest: it sends the pings,
/// and ends with an error when the Rollcall Connector has been silent for too
/// long.
struct Incoming(Shared);

/// A WebSocket as the channel the mux runs over.
fn channel(socket: WebSocket, ping: Duration, silence: Duration) -> (Outgoing, Incoming) {
    let mut ping = tokio::time::interval_at(Instant::now() + ping, ping);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let shared = Arc::new(Mutex::new(Socket {
        socket,
        ping,
        ping_due: false,
        unflushed: false,
        quiet: Box::pin(tokio::time::sleep(silence)),
        silence,
    }));
    (Outgoing(shared.clone()), Incoming(shared))
}

impl Sink<Vec<u8>> for Outgoing {
    type Error = axum::Error;

    fn poll_ready(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut lock(&self.0).socket).poll_ready(cx)
    }

    fn start_send(self: Pin<&mut Self>, frame: Vec<u8>) -> Result<(), Self::Error> {
        Pin::new(&mut lock(&self.0).socket).start_send(Message::Binary(frame.into()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut lock(&self.0).socket).poll_flush(cx)
    }

    fn poll_close(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut lock(&self.0).socket).poll_close(cx)
    }
}

impl Outgoing {
    /// Closes the WebSocket with `code` and `text`, and waits a moment for the
    /// Rollcall Connector's own close, so it reads ours before the connection
    /// goes. Whatever fails here, the connection is dropped after it.
    async fn close(self, code: u16, text: &str) {
        let shared = &self.0;
        let goodbye = async {
            poll_fn(|cx| Pin::new(&mut lock(shared).socket).poll_ready(cx)).await?;
            let frame = CloseFrame {
                code,
                reason: text.into(),
            };
            Pin::new(&mut lock(shared).socket).start_send(Message::Close(Some(frame)))?;
            poll_fn(|cx| Pin::new(&mut lock(shared).socket).poll_flush(cx)).await?;
            // What the connector still sends is read and dropped until its
            // close, or the end.
            loop {
                match poll_fn(|cx| Pin::new(&mut lock(shared).socket).poll_next(cx)).await {
                    Some(Ok(Message::Close(_))) => break,
                    Some(Ok(_)) => {}
                    // Nothing more can be read (after a message that was
                    // too large, say). Dropping the connection now, with
                    // what the connector sent still unread, could reset it
                    // before the connector has read the close.
                    Some(Err(_)) | None => {
                        tokio::time::sleep(LINGER).await;
                        break;
                    }
                }
            }
            Ok::<(), axum::Error>(())
        };
        let _ = tokio::time::timeout(CLOSE_WAIT, goodbye).await;
    }
}

impl Stream for Incoming {
    type Item = Result<Vec<u8>, String>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut guard = lock(&self.0);
        let s = &mut *guard;
        // What has come, first: anything at all says the connector is there.
        loop {
            match Pin::new(&mut s.socket).poll_next(cx) {
                Poll::Pending => break,
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Ready(Some(Err(e))) if too_large(&e) => {
                    return Poll::Ready(Some(Err(TOO_LARGE.to_string())));
                }
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Some(Err(e.to_string()))),
                Poll::Ready(Some(Ok(message))) => {
                    let until = Instant::now() + s.silence;
                    s.quiet.as_mut().reset(until);
                    match message {
                        Message::Binary(frame) => return Poll::Ready(Some(Ok(frame.to_vec()))),
                        Message::Close(_) => return Poll::Ready(None),
                        // A pong, a ping (the socket answers it itself) or
                        // text, which the protocol has none of.
                        _ => {}
                    }
                }
            }
        }
        // Polled after any reset above, so the task is woken at the time
        // that counts now.
        if s.quiet.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Some(Err(SILENT.to_string())));
        }
        while s.ping.poll_tick(cx).is_ready() {
            s.ping_due = true;
        }
        // The ping waits its turn behind a frame that is still going out:
        // the socket takes it only when it has room, like any frame.
        if s.ping_due
            && let Poll::Ready(ready) = Pin::new(&mut s.socket).poll_ready(cx)
        {
            let sent = ready.and_then(|()| {
                Pin::new(&mut s.socket).start_send(Message::Ping(Default::default()))
            });
            if let Err(e) = sent {
                return Poll::Ready(Some(Err(e.to_string())));
            }
            s.ping_due = false;
            s.unflushed = true;
        }
        if s.unflushed {
            match Pin::new(&mut s.socket).poll_flush(cx) {
                Poll::Ready(Ok(())) => s.unflushed = false,
                Poll::Ready(Err(e)) => return Poll::Ready(Some(Err(e.to_string()))),
                Poll::Pending => {}
            }
        }
        Poll::Pending
    }
}
