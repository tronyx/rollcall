//! Slices from the slicer script: `POST /api/slice`, outside the page's
//! sign-in, with a code of its own for each computer.
//!
//! A code adds slices and opens nothing else. Only its SHA-256 is kept, and it
//! is shown once. A web page can't send one: it would need the header
//! `Authorization`, for which a browser first asks a leave nobody gives.

use super::auth::{Body, Limiter, bucket, failed, hex, too_many};
use super::error;
use crate::slices::{AddError, Slice, Slices};
use crate::state::{Computer, Store};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use chrono::{DateTime, Utc};
use rand_core::{OsRng, RngCore};
use rollcall_link::discover;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// What every code starts with.
const PREFIX: &str = "rcs_";
/// The most computers that may send slices.
pub const MAX_COMPUTERS: usize = 32;
/// The most of a slice's lines, as in Rollcall.
const MAX_GCODE: usize = 64 * 1024;
/// The largest request: those lines as JSON, and the rest.
pub const MAX_BODY: usize = 2 * MAX_GCODE + 8 * 1024;
/// Stands for a request that was larger.
const TOO_MUCH: &[u8] = &[0; MAX_BODY + 1];
/// The longest file name kept, in characters.
const MAX_FILE: usize = 200;
/// Wrong codes an address gets in [`WRONG_WINDOW`]. Counted apart from wrong
/// passwords, so neither keeps anyone from the other.
const WRONG: u32 = 10;
const WRONG_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Slices a computer may send in a minute.
const A_MINUTE: u32 = 60;

/// Why a slice wasn't taken.
enum Refused {
    /// Too many: how long to wait.
    Wait(Duration),
    Because(StatusCode, &'static str, &'static str),
    /// The log says why.
    Failed,
}

/// What the routes here share.
pub struct Taking {
    store: Arc<Store>,
    pub(crate) slices: Arc<Slices>,
    /// The page's certificate, for the script to know this connector by.
    /// None for an app on someone's own computer, which takes slices from
    /// that computer only and another way.
    fingerprint: Option<String>,
    wrong: Limiter<IpAddr>,
    minute: Limiter<Uuid>,
}

impl Taking {
    /// For computers on the network, with a code each.
    pub fn new(store: Arc<Store>, slices: Arc<Slices>, fingerprint: String) -> Arc<Taking> {
        Taking::with(store, slices, Some(fingerprint))
    }

    /// For the computer the connector is an app on: slices come through
    /// [`Taking::answer`].
    pub fn local(store: Arc<Store>, slices: Arc<Slices>) -> Arc<Taking> {
        Taking::with(store, slices, None)
    }

    fn with(store: Arc<Store>, slices: Arc<Slices>, fingerprint: Option<String>) -> Arc<Taking> {
        Arc::new(Taking {
            store,
            slices,
            fingerprint,
            wrong: Limiter::new(WRONG, WRONG_WINDOW),
            minute: Limiter::new(A_MINUTE, Duration::from_secs(60)),
        })
    }

    /// The computer whose code the request has.
    fn computer(&self, headers: &HeaderMap) -> Option<Uuid> {
        let code = headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?
            .trim();
        // Compared as hashes of 32 random bytes: how long that takes tells
        // nothing about a code.
        let hash = hash(code.strip_prefix(PREFIX).map(|_| code)?);
        let computers = self.store.get().computers;
        computers.iter().find(|c| c.code_hash == hash).map(|c| c.id)
    }

    /// Keeps the slice in `body`, from `computer`.
    fn hand_over(&self, computer: Uuid, body: &[u8]) -> Result<(), Refused> {
        self.minute
            .take(computer, Instant::now())
            .map_err(Refused::Wait)?;
        let too_large = Refused::Because(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "That's more than a slice has.",
        );
        if body.len() > MAX_BODY {
            return Err(too_large);
        }
        let bad = |code, message| Refused::Because(StatusCode::BAD_REQUEST, code, message);
        let body: SliceBody =
            serde_json::from_slice(body).map_err(|_| bad("bad_request", "That isn't a slice."))?;
        if body.gcode.len() > MAX_GCODE {
            return Err(too_large);
        }
        let name = discover::clean_to(&body.name, MAX_FILE);
        // Rollcall does the real reading.
        let uses = body.gcode.lines().any(|line| {
            ["; filament used", "; total filament", "; filament:"]
                .iter()
                .any(|start| line.starts_with(start))
        });
        if name.is_empty() || !uses {
            return Err(bad(
                "no_filament",
                "That file doesn't say how much filament it uses.",
            ));
        }
        let slice = Slice {
            id: body.id,
            name,
            sliced_at: body.sliced_at,
            gcode: body.gcode,
        };
        self.slices.add(slice, computer).map_err(|e| match e {
            AddError::NotPaired => Refused::Because(
                StatusCode::CONFLICT,
                "not_paired",
                "This Rollcall Connector isn't paired with Rollcall.",
            ),
            AddError::NotSaved(e) => {
                tracing::error!(error = %e, "a slice couldn't be kept");
                Refused::Failed
            }
        })
    }

    /// What the script on this computer is told for `body`, the slice as
    /// JSON: one line of JSON, with the status a web answer would have and,
    /// for anything but 202, why.
    pub fn answer(&self, body: &[u8]) -> String {
        let (status, message) = match self.hand_over(Uuid::nil(), body) {
            Ok(()) => return format!("{}\n", json!({ "status": 202 })),
            Err(Refused::Wait(_)) => (429, "Too many slices. Try again in a minute."),
            Err(Refused::Because(status, _, message)) => (status.as_u16(), message),
            Err(Refused::Failed) => (500, "The Rollcall Connector's log says what went wrong."),
        };
        format!("{}\n", json!({ "status": status, "message": message }))
    }

    /// For the page's state.
    pub(crate) fn state(&self) -> Value {
        let status = self.slices.status();
        let computers: Vec<Value> = self
            .store
            .get()
            .computers
            .iter()
            .map(|c| json!({ "id": c.id, "name": c.name, "added": super::api::rfc3339(c.added) }))
            .collect();
        json!({
            "local": self.fingerprint.is_none(),
            "computers": computers,
            "waiting": status.waiting,
            "why": status.why,
            "last": status.last.map(|(name, at)| {
                json!({ "name": name, "at": super::api::rfc3339(at) })
            }),
            "dropped": status.dropped,
        })
    }
}

fn hash(code: &str) -> String {
    hex(&Sha256::digest(code.as_bytes()))
}

/// `POST /api/slice`, for [`super::app`] to leave outside the sign-in.
pub(crate) fn open_routes(taking: Arc<Taking>) -> Router {
    Router::new()
        .route("/api/slice", post(take))
        .with_state(taking)
}

/// Adding and removing computers, for [`super::app`] to put behind it.
pub(crate) fn page_routes(taking: Arc<Taking>) -> Router {
    Router::new()
        .route("/api/computers", post(add))
        .route("/api/computers/{id}", delete(remove))
        .with_state(taking)
}

#[derive(Deserialize)]
struct SliceBody {
    id: Uuid,
    name: String,
    sliced_at: DateTime<Utc>,
    gcode: String,
}

/// 202 once the slice is on the disk here. Sending it on comes after.
async fn take(
    State(taking): State<Arc<Taking>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    req: Request,
) -> Response {
    let now = Instant::now();
    // The code first: without one, nothing is read. A right one is never held
    // up by wrong ones from its address.
    let Some(computer) = taking.computer(req.headers()) else {
        let ip = bucket(from.ip());
        return match taking.wrong.take(ip, now) {
            Ok(()) => {
                tracing::warn!(%ip, "a slice with a wrong code");
                error(
                    StatusCode::UNAUTHORIZED,
                    "wrong_code",
                    "This computer isn't on the Rollcall Connector's list. Add it on its page, under Slices, and download a new settings file.",
                )
            }
            Err(wait) => too_many(wait),
        };
    };
    // One byte more than fits tells that it doesn't.
    let body = axum::body::to_bytes(req.into_body(), MAX_BODY).await;
    let body = body.as_deref().unwrap_or(TOO_MUCH);
    match taking.hand_over(computer, body) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(Refused::Wait(wait)) => too_many(wait),
        Err(Refused::Because(status, code, message)) => error(status, code, message),
        Err(Refused::Failed) => failed(),
    }
}

#[derive(Deserialize)]
struct NewComputer {
    name: String,
}

/// Adds a computer: its code and the certificate's fingerprint, for its
/// settings file. The code is said this once.
async fn add(State(taking): State<Arc<Taking>>, Body(body): Body<NewComputer>) -> Response {
    let name = discover::clean_to(&body.name, usize::MAX);
    if name.is_empty() || name.chars().count() > super::api::MAX_NAME {
        return error(
            StatusCode::BAD_REQUEST,
            "name",
            "Type a name for the computer, of at most 64 characters.",
        );
    }
    let mut secret = [0u8; 32];
    OsRng.fill_bytes(&mut secret);
    let code = format!("{PREFIX}{}", hex(&secret));
    let computer = Computer {
        id: Uuid::new_v4(),
        name,
        code_hash: hash(&code),
        added: Utc::now(),
    };
    let id = computer.id;
    let added = taking.store.update_if(|s| {
        let room = s.computers.len() < MAX_COMPUTERS;
        if room {
            s.computers.push(computer);
        }
        room
    });
    match added {
        Ok(true) => (
            StatusCode::CREATED,
            Json(json!({ "id": id, "code": code, "fingerprint": taking.fingerprint })),
        )
            .into_response(),
        Ok(false) => error(
            StatusCode::CONFLICT,
            "too_many_computers",
            "At most 32 computers can send slices. Remove one first.",
        ),
        Err(e) => {
            tracing::error!(error = %e, "a computer couldn't be added");
            failed()
        }
    }
}

/// Removes a computer: its code stops working, and its slices that still
/// wait are dropped.
async fn remove(State(taking): State<Arc<Taking>>, Path(id): Path<Uuid>) -> Response {
    let removed = taking.store.update_if(|s| {
        let before = s.computers.len();
        s.computers.retain(|c| c.id != id);
        s.computers.len() < before
    });
    match removed {
        Ok(_) => {
            taking.slices.clear_from(id);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "a computer couldn't be removed");
            failed()
        }
    }
}

#[cfg(test)]
mod tests;
