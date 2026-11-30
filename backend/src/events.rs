//! Live updates: after a change through the API, the accounts that can see it
//! are told which part changed, over server-sent events, so open pages can
//! reload it.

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
use tokio::sync::broadcast::{self, error::RecvError};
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
pub struct Events(broadcast::Sender<Arc<Change>>);

impl Default for Events {
    fn default() -> Self {
        Self(broadcast::channel(256).0)
    }
}

impl Events {
    pub fn send(&self, change: Change) {
        // No one listening is fine.
        let _ = self.0.send(Arc::new(change));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Change>> {
        self.0.subscribe()
    }
}

/// Topics whose changes no page shows.
fn quiet(topic: &str) -> bool {
    // MCP announces its own changes, by what they changed.
    matches!(topic, "" | "auth" | "events" | "mcp")
}

/// The id a tab sent, if it looks like one.
fn client_id(headers: &HeaderMap) -> Option<String> {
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
    // needs the other account to reload.
    let before = audience(&state.pool, me).await.unwrap_or_default();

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

/// `GET /api/events`: the changes the signed-in account can see, as
/// server-sent `change` events with `{"topic", "client"}`. A `change` with
/// topic `*` means some were missed, so reload everything.
pub async fn stream(State(state): State<AppState>, CurrentUser(user): CurrentUser) -> Response {
    let rx = state.events.subscribe();
    let until = tokio::time::Instant::now() + STREAM_LIFETIME;
    let events = changes(rx, user.id, until);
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
    me: Uuid,
    until: tokio::time::Instant,
) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(rx, move |mut rx| async move {
        loop {
            let next = tokio::time::timeout_at(until, rx.recv()).await.ok()?;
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
            return Some((Ok(event), rx));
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
}
