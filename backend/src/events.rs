//! Live updates: after a change through the API, the accounts that can see it
//! are told which part changed, over server-sent events, so open pages can
//! reload it. It also carries the word that the server is shutting down, to
//! the streams and the background jobs, which stop then.

use crate::{AppState, auth::CurrentUser, db::q, error::AppResult};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method},
    middleware::Next,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::stream::{self, Stream};
use serde::Serialize;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::{
    broadcast::{self, error::RecvError},
    watch,
};
use uuid::Uuid;

/// The header a browser tab sends with its own id, so it can skip the
/// events its own changes caused.
pub const CLIENT_HEADER: &str = "x-rollcall-client";

/// A stream is closed after this long, and the browser opens a new one, so
/// a signed-out session doesn't keep receiving events.
const STREAM_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// One change, for the accounts in `users`.
#[derive(Debug, Clone)]
pub struct Change {
    /// What changed: the first part of the API path, like `spools`.
    pub topic: String,
    /// The tab that made the change, if it said.
    pub client: Option<String>,
    pub users: Vec<Uuid>,
}

#[derive(Serialize)]
struct Payload<'a> {
    topic: &'a str,
    client: Option<&'a str>,
}

/// Where changes are announced.
#[derive(Clone)]
pub struct Events {
    changes: broadcast::Sender<Arc<Change>>,
    /// True once the server is shutting down.
    closing: Arc<watch::Sender<bool>>,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            changes: broadcast::channel(256).0,
            closing: Arc::new(watch::channel(false).0),
        }
    }
}

impl Events {
    pub fn send(&self, change: Change) {
        // No one listening is fine.
        let _ = self.changes.send(Arc::new(change));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Change>> {
        self.changes.subscribe()
    }

    /// The server is shutting down: the open streams end, so the server
    /// isn't kept up by a page left open, and the background jobs stop.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// Waits until the server is shutting down.
    pub async fn closed(&self) {
        closed(&mut self.closing.subscribe()).await
    }

    /// Runs a background job until it ends or the server is shutting down.
    /// It's dropped where it waits then, so use it for jobs that can be cut
    /// off: the ones that should finish what they're doing wait for
    /// `closed` themselves, between two rounds.
    pub fn spawn(
        &self,
        job: impl Future<Output = ()> + Send + 'static,
    ) -> tokio::task::JoinHandle<()> {
        let events = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = job => {}
                _ = events.closed() => {}
            }
        })
    }
}

async fn closed(closing: &mut watch::Receiver<bool>) {
    // An error is the sender gone, which is the server gone.
    let _ = closing.wait_for(|closing| *closing).await;
}

/// Topics whose changes no page shows.
fn quiet(topic: &str) -> bool {
    // MCP announces its own changes, by what they changed.
    matches!(topic, "" | "auth" | "events" | "mcp")
}

/// Topics whose changes can end a share: a location or its shares, an
/// account an admin deletes, a restore. Only these need to know who could
/// see things before the change as well as after it.
fn ends_shares(topic: &str) -> bool {
    matches!(topic, "locations" | "admin" | "backups")
}

/// The id a tab sent, if it looks like one.
pub(crate) fn client_id(headers: &HeaderMap) -> Option<String> {
    let id = headers.get(CLIENT_HEADER)?.to_str().ok()?;
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| id.to_string())
}

/// The accounts that see `me`'s changes: `me`, the accounts `me` shares a
/// location with, and the owners of locations shared with `me`.
pub async fn audience(pool: &crate::db::Db, me: Uuid) -> AppResult<Vec<Uuid>> {
    let mut users: Vec<Uuid> = pool
        .column(
            q("SELECT ls.user_id FROM location_shares ls \
               JOIN locations l ON l.id = ls.location_id WHERE l.owner_id = $1 \
               UNION SELECT l.owner_id FROM location_shares ls \
               JOIN locations l ON l.id = ls.location_id WHERE ls.user_id = $2")
            .bind(me)
            .bind(me),
        )
        .await?;
    users.push(me);
    Ok(users)
}

/// Middleware for the signed-in routes: after a change succeeds, tell the
/// accounts that can see it. Runs inside `require_user`.
pub async fn announce(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let topic = req
        .uri()
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    let me = req.extensions().get::<CurrentUser>().map(|u| u.0.id);
    let (Some(me), false) = (me, quiet(&topic)) else {
        return next.run(req).await;
    };
    let client = client_id(req.headers());
    // Who could see it before, too: a share that this change removes still
    // needs the other account to reload. Nothing else changes who sees
    // what, so other requests ask once, afterwards.
    let before = if ends_shares(&topic) {
        audience(&state.pool, me).await.unwrap_or_default()
    } else {
        Vec::new()
    };

    let res = next.run(req).await;
    if res.status().is_success() {
        let mut users = audience(&state.pool, me).await.unwrap_or_default();
        users.extend(before);
        users.sort();
        users.dedup();
        state.events.send(Change {
            topic,
            client,
            users,
        });
    }
    res
}

/// The route of the live stream, with its description.
pub fn routes() -> utoipa_axum::router::OpenApiRouter<AppState> {
    crate::openapi::area(
        "Live updates",
        utoipa_axum::router::OpenApiRouter::default().routes(utoipa_axum::routes!(stream)),
    )
}

/// `GET /api/events`: the changes the signed-in account can see, as
/// server-sent `change` events with `{"topic", "client"}`. A `change` with
/// topic `*` means some were missed, so reload everything. The stream ends
/// when the server shuts down.
#[utoipa::path(
    get,
    path = "/events",
    summary = "Live updates, as server-sent events",
    responses((
        status = 200,
        description = "A stream of `change` events, each with `{\"topic\", \"client\"}` as its data.",
        body = String,
        content_type = "text/event-stream",
    )),
)]
pub async fn stream(State(state): State<AppState>, CurrentUser(user): CurrentUser) -> Response {
    let rx = state.events.subscribe();
    let until = tokio::time::Instant::now() + STREAM_LIFETIME;
    let events = changes(rx, state.events.closing.subscribe(), user.id, until);
    let mut res = Sse::new(events)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    // Tell nginx and similar proxies not to hold the stream back.
    res.headers_mut()
        .insert("x-accel-buffering", "no".parse().unwrap());
    res.headers_mut()
        .insert("cache-control", "no-cache".parse().unwrap());
    res
}

fn changes(
    rx: broadcast::Receiver<Arc<Change>>,
    closing: watch::Receiver<bool>,
    me: Uuid,
    until: tokio::time::Instant,
) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((rx, closing), move |(mut rx, mut closing)| async move {
        loop {
            let next = tokio::select! {
                next = tokio::time::timeout_at(until, rx.recv()) => next.ok()?,
                _ = closed(&mut closing) => return None,
            };
            let payload = match &next {
                Ok(change) if change.users.contains(&me) => Payload {
                    topic: &change.topic,
                    client: change.client.as_deref(),
                },
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => Payload {
                    topic: "*",
                    client: None,
                },
                Err(RecvError::Closed) => return None,
            };
            let event = Event::default()
                .event("change")
                .json_data(payload)
                .unwrap_or_default();
            return Some((Ok(event), (rx, closing)));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ids() {
        let mut h = HeaderMap::new();
        assert_eq!(client_id(&h), None);
        h.insert(CLIENT_HEADER, "tab-1_a".parse().unwrap());
        assert_eq!(client_id(&h).as_deref(), Some("tab-1_a"));
        h.insert(CLIENT_HEADER, "no spaces".parse().unwrap());
        assert_eq!(client_id(&h), None);
        h.insert(CLIENT_HEADER, "x".repeat(65).parse().unwrap());
        assert_eq!(client_id(&h), None);
    }

    #[tokio::test]
    async fn background_jobs_stop_with_the_server() {
        let events = Events::default();
        let job = events.spawn(std::future::pending());
        let done = events.spawn(async {});
        tokio::time::timeout(Duration::from_secs(2), done)
            .await
            .expect("a job that ends is over")
            .unwrap();
        assert!(!job.is_finished());
        events.close();
        tokio::time::timeout(Duration::from_secs(2), job)
            .await
            .expect("stopped with the server")
            .unwrap();
        // Asked afterwards, it's known at once.
        tokio::time::timeout(Duration::from_secs(2), events.closed())
            .await
            .expect("closed");
    }
}
