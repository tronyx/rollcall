//! The page's own API, behind [`super::auth::guard`]: what the connector's
//! state is, pairing it with Rollcall, its name, its list of printers and
//! a scan of a range of addresses.
//!
//! Every change to the list is a change to the store, which the tunnel
//! watches: Rollcall is sent the new list right away. Nothing here can be
//! reached through the tunnel, so Rollcall can neither add to the list nor
//! start a scan.

use super::auth::{Body, failed};
use super::error;
use super::slices::Taking;
use crate::link::LinkStatus;
use crate::list::{Entry, ListError, Via};
use crate::pair::{self, PairError, Paired};
use crate::state::Store;
use crate::{trust, watch};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::future::BoxFuture;
use rollcall_link::ConnectionKind;
use rollcall_link::discover::{self, Report, SCAN_LIMIT, scan};
use rustls::ClientConfig;
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::{Mutex, watch as channel};
use url::Url;
use uuid::Uuid;

/// The longest name a connector may have, in characters.
pub const MAX_NAME: usize = discover::MAX_TEXT;

const ALREADY_PAIRED: &str = "This Rollcall Connector is already paired. Unpair it first.";
const SCAN_RUNNING: &str = "A scan is already running.";
const REMOVED: &str = "This Rollcall Connector was removed from Rollcall. Pair it again.";
const NO_NAME: &str = "Type a name for this Rollcall Connector.";
const LONG_NAME: &str = "Use at most 64 characters.";
const NO_KIND: &str =
    "Choose what kind of printer it is: Bambu Lab, Moonraker, OctoPrint or PrusaLink.";
const LISTED: &str = "That printer is already on the list.";
const NO_ENTRY: &str = "That printer isn't on the list any more. Reload the page.";
const NO_SUGGESTION: &str = "That printer isn't suggested any more. Reload the page.";
const NOT_A_MOVE: &str = "That suggestion isn't this printer at a new address.";
const NOT_SAVED: &str = "The Rollcall Connector was added in Rollcall, but it couldn't save the pairing here. Remove it in Rollcall, then pair it again. Its log says why.";

/// Pairing, as the page asks for it: Rollcall's address, the code, and the
/// TLS settings to reach it with.
pub(crate) type Pairer = Arc<
    dyn Fn(Url, String, Arc<ClientConfig>) -> BoxFuture<'static, Result<Paired, PairError>>
        + Send
        + Sync,
>;
/// A scan of the addresses [`scan::parse_range`] gave.
pub(crate) type Scanner = Arc<dyn Fn(Vec<Ipv4Addr>) -> BoxFuture<'static, Report> + Send + Sync>;

/// What the API's routes share. Cheap to clone.
#[derive(Clone)]
pub struct Api(Arc<Inner>);

struct Inner {
    store: Arc<Store>,
    status: channel::Receiver<LinkStatus>,
    /// Held through a pairing, so two can't both pair the connector.
    pairing: Mutex<()>,
    /// Held through a scan: one at a time.
    scanning: Mutex<()>,
    pairer: Pairer,
    scanner: Scanner,
    /// Taking slices, for a connector that does.
    taking: Option<Arc<Taking>>,
}

impl Api {
    /// The API for the connector whose state `store` holds, and whose tunnel
    /// says how it is in `status`.
    pub fn new(store: Arc<Store>, status: channel::Receiver<LinkStatus>) -> Api {
        let pairer: Pairer = Arc::new(|address, code, tls| {
            Box::pin(async move { pair::pair(&address, &code, tls).await })
        });
        let scanner: Scanner =
            Arc::new(|hosts| Box::pin(scan::scan(hosts, &scan::PORTS, SCAN_LIMIT)));
        Api::with(store, status, pairer, scanner)
    }

    /// [`Api::new`] with pairing and scanning given: tests give pretend
    /// ones.
    pub(crate) fn with(
        store: Arc<Store>,
        status: channel::Receiver<LinkStatus>,
        pairer: Pairer,
        scanner: Scanner,
    ) -> Api {
        Api(Arc::new(Inner {
            store,
            status,
            pairing: Mutex::new(()),
            scanning: Mutex::new(()),
            pairer,
            scanner,
            taking: None,
        }))
    }

    /// With slices taken from the slicer script. Called before the API is
    /// shared with anything.
    pub fn taking_slices(self, taking: Arc<Taking>) -> Api {
        let inner = Arc::into_inner(self.0).expect("not shared yet");
        Api(Arc::new(Inner {
            taking: Some(taking),
            ..inner
        }))
    }

    pub(super) fn taking(&self) -> Option<Arc<Taking>> {
        self.0.taking.clone()
    }
}

/// The routes of this module, for [`super::app`] to put behind the guard.
pub fn routes() -> Router<Api> {
    Router::new()
        .route("/api/state", get(state))
        .route("/api/pair", post(pair))
        .route("/api/unpair", post(unpair))
        .route("/api/name", put(name))
        .route("/api/list", post(add))
        .route("/api/list/{id}", delete(remove))
        .route("/api/list/{id}/move", post(move_to))
        .route("/api/scan", post(scan))
}

/// A time as the API writes it: RFC 3339, in UTC, to the second.
pub(super) fn rfc3339(at: impl Into<DateTime<Utc>>) -> String {
    at.into().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// How the tunnel is, as the page is told.
fn status_json(status: &LinkStatus) -> Value {
    let time = |at: &SystemTime| rfc3339(*at);
    match status {
        LinkStatus::Unpaired => json!({ "state": "unpaired" }),
        LinkStatus::Connecting => json!({ "state": "connecting" }),
        LinkStatus::Connected { since } => json!({ "state": "connected", "since": time(since) }),
        LinkStatus::Waiting { until, reason } => {
            json!({ "state": "waiting", "until": time(until), "reason": reason })
        }
        LinkStatus::Removed => json!({ "state": "removed", "reason": REMOVED }),
        LinkStatus::NeedsUpdate => json!({ "state": "needs_update" }),
    }
}

async fn state(State(api): State<Api>) -> Json<Value> {
    let mut state = api.0.store.get();
    // What the watch hasn't dropped yet is left out all the same.
    watch::prune(&mut state, Utc::now());
    let suggestions: Vec<Value> = state
        .suggestions
        .iter()
        .map(|s| {
            // Cleaned again: a state file can have been changed by hand.
            let clean = |text: &Option<String>| text.as_deref().and_then(discover::clean);
            let found = discover::Found {
                kind: s.found.kind,
                host: s.found.host.clone(),
                name: clean(&s.found.name),
                serial: clean(&s.found.serial),
                model: clean(&s.found.model),
            };
            // Pruning kept only suggestions that make an entry.
            let heard = Entry::from_found(&s.found);
            // One kept before the connector wrote down how: by SSDP when its
            // sender is known, and otherwise as unchecked as mDNS.
            let via = s.via.unwrap_or(match s.source {
                Some(_) => Via::Ssdp,
                None => Via::Mdns,
            });
            // Who sent it, when that isn't the address it names.
            let sender = s
                .source
                .filter(|from| heard.as_ref().is_none_or(|e| e.host != *from));
            json!({
                "id": s.id,
                "found": found,
                "moves": s.moves,
                "seen": rfc3339(s.seen),
                "via": via,
                "sender": sender,
                "ports": heard.map(|e| e.ports).unwrap_or_default(),
            })
        })
        .collect();
    let status = status_json(&api.0.status.borrow());
    Json(json!({
        "name": state.name,
        "address": state.address,
        "status": status,
        "list": state.list,
        "suggestions": suggestions,
        "trust": state.trust_pem.is_some(),
        "version": crate::VERSION,
        // None for a connector that takes no slices.
        "slices": api.0.taking.as_ref().map(|t| t.state()),
    }))
}

// No `Debug`: it has the pairing code in it.
#[derive(Deserialize)]
struct PairBody {
    address: String,
    code: String,
    /// A certificate to trust for Rollcall. Left out or empty, none: a
    /// certificate saved for an earlier pairing is removed.
    /// already (if any) is kept; empty, it is removed.
    #[serde(default)]
    trust_pem: Option<String>,
}

/// Pairs the connector: on success its address, key and certificate are kept,
/// and the tunnel (watching the store) connects. A pairing that fails
/// changes nothing.
async fn pair(State(api): State<Api>, Body(body): Body<PairBody>) -> Response {
    let _pairing = api.0.pairing.lock().await;
    let store = &api.0.store;
    if store.key().is_some() {
        return error(StatusCode::CONFLICT, "already_paired", ALREADY_PAIRED);
    }
    let address = match pair::normalise(&body.address) {
        Ok(address) => address,
        Err(why) => return error(StatusCode::BAD_REQUEST, "address", &why.to_string()),
    };
    let before = store.get();
    let pem = body
        .trust_pem
        .map(|pem| pem.trim().to_owned())
        .filter(|pem| !pem.is_empty());
    let tls = match trust::client_config(pem.as_deref()) {
        Ok(tls) => tls,
        Err(why) => return error(StatusCode::BAD_REQUEST, "trust", &why.to_string()),
    };
    let paired = match (api.0.pairer)(address.clone(), body.code.trim().to_owned(), tls).await {
        Ok(paired) => paired,
        Err(why) => return pair_error(&why),
    };
    // The address first: without a key the tunnel waits, and once the key
    // is kept it connects to the new address.
    // Rollcall has the connector by now. When it can't be kept here, the
    // customer is told to remove it there: it isn't undone over the
    // network.
    let not_kept = |e: &dyn std::fmt::Display| {
        tracing::error!(
            connector = %paired.connector_id,
            error = %e,
            "paired, but the pairing couldn't be kept: remove this Rollcall Connector in Rollcall"
        );
        error(StatusCode::INTERNAL_SERVER_ERROR, "not_saved", NOT_SAVED)
    };
    if let Err(e) = store.update(|s| {
        s.address = Some(pair::text(&address));
        s.trust_pem = pem;
    }) {
        return not_kept(&e);
    }
    if let Err(e) = store.set_key(Some(&paired.key)) {
        // Put back as it was here.
        let _ = store.update(|s| {
            s.address = before.address;
            s.trust_pem = before.trust_pem;
        });
        return not_kept(&e);
    }
    tracing::info!(connector = %paired.connector_id, "paired with Rollcall");
    StatusCode::NO_CONTENT.into_response()
}

/// The answer for a pairing that didn't work, in the words of
/// [`PairError`].
fn pair_error(why: &PairError) -> Response {
    let text = why.to_string();
    match why {
        PairError::Code => error(StatusCode::BAD_REQUEST, "wrong_code", &text),
        PairError::Address(_) => error(StatusCode::BAD_REQUEST, "address", &text),
        PairError::Wait(seconds) => {
            let mut res = error(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", &text);
            res.headers_mut().insert(
                header::RETRY_AFTER,
                HeaderValue::from_str(&seconds.to_string()).expect("digits"),
            );
            res
        }
        PairError::Certificate => error(StatusCode::BAD_GATEWAY, "certificate", &text),
        PairError::Unreachable => error(StatusCode::BAD_GATEWAY, "unreachable", &text),
        PairError::NotRollcall(_) => error(StatusCode::BAD_GATEWAY, "not_rollcall", &text),
    }
}

/// Forgets the key: the tunnel closes. The list, the address and the
/// certificate are kept for the next pairing; slices still waiting go, as
/// they were for the Rollcall it forgets.
async fn unpair(State(api): State<Api>) -> Response {
    let _pairing = api.0.pairing.lock().await;
    if let Err(e) = api.0.store.set_key(None) {
        tracing::error!(error = %e, "the key couldn't be removed");
        return failed();
    }
    // After the key: none is taken without one.
    if let Some(taking) = &api.0.taking {
        taking.slices.clear();
    }
    tracing::info!("unpaired from Rollcall");
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct NameBody {
    name: String,
}

/// The connector's name, as its page shows it and as it tells Rollcall: the
/// tunnel connects again to say it.
async fn name(State(api): State<Api>, Body(body): Body<NameBody>) -> Response {
    // Counted once cleaned: what can't be seen doesn't count.
    let name = discover::clean_to(&body.name, usize::MAX);
    if name.chars().count() > MAX_NAME {
        return error(StatusCode::BAD_REQUEST, "too_long", LONG_NAME);
    }
    if name.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no_name", NO_NAME);
    }
    if let Err(e) = api.0.store.update(|s| s.name = name) {
        tracing::error!(error = %e, "the name couldn't be kept");
        return failed();
    }
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AddBody {
    /// A suggestion approved.
    Approve { suggestion: Uuid },
    /// A printer typed in. The port is left out for a Bambu Lab printer.
    ByHand {
        kind: String,
        host: String,
        #[serde(default)]
        port: Option<u64>,
        #[serde(default)]
        name: Option<String>,
    },
}

/// What a change to the list came to, worked out under the store's lock.
enum Outcome {
    Done(StatusCode, Entry),
    Refused(StatusCode, &'static str, String),
}

impl Outcome {
    fn refused(status: StatusCode, code: &'static str, text: &str) -> Outcome {
        Outcome::Refused(status, code, text.to_owned())
    }
}

/// Runs `f` on the state under the store's lock, and keeps what it changed
/// when it says it did.
fn change(api: &Api, f: impl FnOnce(&mut crate::state::State) -> (bool, Outcome)) -> Response {
    let mut outcome = None;
    let kept = api.0.store.update_if(|state| {
        let (changed, result) = f(state);
        outcome = Some(result);
        changed
    });
    if let Err(e) = kept {
        tracing::error!(error = %e, "the list couldn't be kept");
        return failed();
    }
    match outcome {
        Some(Outcome::Done(status, entry)) => (status, Json(entry)).into_response(),
        Some(Outcome::Refused(status, code, text)) => error(status, code, &text),
        None => failed(),
    }
}

/// Adds a printer to the list: a suggestion approved, or one typed in.
async fn add(State(api): State<Api>, Body(body): Body<AddBody>) -> Response {
    match body {
        AddBody::Approve { suggestion } => change(&api, |state| {
            let Some(at) = state.suggestions.iter().position(|s| s.id == suggestion) else {
                return (
                    false,
                    Outcome::refused(StatusCode::NOT_FOUND, "not_found", NO_SUGGESTION),
                );
            };
            let Some(entry) = Entry::from_found(&state.suggestions[at].found) else {
                let text = ListError::NotPrivate.to_string();
                return (
                    false,
                    Outcome::Refused(StatusCode::BAD_REQUEST, "not_private", text),
                );
            };
            // A printer on the list heard at a new address: approving it
            // is the move.
            if let Some(id) = state.suggestions[at].moves
                && let Some(listed) = state.list.iter().position(|e| e.id == id)
            {
                return apply_move(state, at, listed);
            }
            state.suggestions.remove(at);
            let same =
                |e: &&Entry| e.kind == entry.kind && e.host == entry.host && e.ports == entry.ports;
            let done = match state.list.iter().find(same) {
                Some(listed) => Outcome::Done(StatusCode::OK, listed.clone()),
                None => {
                    state.list.push(entry.clone());
                    Outcome::Done(StatusCode::CREATED, entry)
                }
            };
            watch::prune(state, Utc::now());
            (true, done)
        }),
        AddBody::ByHand {
            kind,
            host,
            port,
            name,
        } => {
            let Some(kind) = ConnectionKind::parse(kind.trim()) else {
                return error(StatusCode::BAD_REQUEST, "kind", NO_KIND);
            };
            let port = match (kind, port.map(u16::try_from)) {
                (ConnectionKind::Bambu, _) => 0,
                (_, Some(Ok(port))) => port,
                _ => 0,
            };
            let entry = match Entry::by_hand(kind, &host, port, name) {
                Ok(entry) => entry,
                Err(why) => {
                    let code = match why {
                        ListError::NotPrivate => "not_private",
                        ListError::Port => "port",
                    };
                    return error(StatusCode::BAD_REQUEST, code, &why.to_string());
                }
            };
            change(&api, |state| {
                let listed = state.list.iter().any(|e| {
                    e.kind == entry.kind && e.host == entry.host && e.ports == entry.ports
                });
                if listed {
                    return (
                        false,
                        Outcome::refused(StatusCode::CONFLICT, "listed", LISTED),
                    );
                }
                state.list.push(entry.clone());
                watch::prune(state, Utc::now());
                (true, Outcome::Done(StatusCode::CREATED, entry))
            })
        }
    }
}

/// The id in a route's path; one that isn't an id names no entry.
fn entry_id(id: &str) -> Option<Uuid> {
    Uuid::try_parse(id).ok()
}

#[derive(Deserialize)]
struct MoveBody {
    suggestion: Uuid,
}

/// Moves an entry to the address a suggestion found it at: only a
/// suggestion that is that printer at a new address. Until then nothing
/// reaches the new address.
async fn move_to(
    State(api): State<Api>,
    Path(id): Path<String>,
    Body(body): Body<MoveBody>,
) -> Response {
    let Some(id) = entry_id(&id) else {
        return error(StatusCode::NOT_FOUND, "not_found", NO_ENTRY);
    };
    change(&api, |state| {
        let Some(at) = state.list.iter().position(|e| e.id == id) else {
            return (
                false,
                Outcome::refused(StatusCode::NOT_FOUND, "not_found", NO_ENTRY),
            );
        };
        let Some(s) = state
            .suggestions
            .iter()
            .position(|s| s.id == body.suggestion)
        else {
            return (
                false,
                Outcome::refused(StatusCode::NOT_FOUND, "not_found", NO_SUGGESTION),
            );
        };
        if state.suggestions[s].moves != Some(id) {
            return (
                false,
                Outcome::refused(StatusCode::BAD_REQUEST, "not_a_move", NOT_A_MOVE),
            );
        }
        apply_move(state, s, at)
    })
}

/// Moves the entry at `at` in the list to the address of the suggestion at
/// `s`, which is that printer heard at a new address. The entry keeps its
/// id, its ports and the customer's name for it; the suggestion goes.
fn apply_move(state: &mut crate::state::State, s: usize, at: usize) -> (bool, Outcome) {
    let Some(heard) = Entry::from_found(&state.suggestions[s].found) else {
        let text = ListError::NotPrivate.to_string();
        return (
            false,
            Outcome::Refused(StatusCode::BAD_REQUEST, "not_private", text),
        );
    };
    state.suggestions.remove(s);
    let entry = &mut state.list[at];
    entry.host = heard.host;
    // What the printer says of itself is brought up to date.
    entry.name = entry.name.take().or(heard.name);
    entry.serial = heard.serial.or(entry.serial.take());
    entry.model = heard.model.or(entry.model.take());
    let moved = entry.clone();
    // Already on the list at the new address: one entry, not two.
    let twin = state.list.iter().position(|e| {
        e.id != moved.id && e.kind == moved.kind && e.host == moved.host && e.ports == moved.ports
    });
    let done = match twin {
        Some(twin) => {
            let kept = state.list[twin].clone();
            state.list.retain(|e| e.id != moved.id);
            kept
        }
        None => moved,
    };
    watch::prune(state, Utc::now());
    (true, Outcome::Done(StatusCode::OK, done))
}

/// Takes a printer off the list: Rollcall can't reach it from then on.
async fn remove(State(api): State<Api>, Path(id): Path<String>) -> Response {
    let Some(id) = entry_id(&id) else {
        return error(StatusCode::NOT_FOUND, "not_found", NO_ENTRY);
    };
    let mut found = false;
    let kept = api.0.store.update_if(|state| {
        let before = state.list.len();
        state.list.retain(|e| e.id != id);
        found = state.list.len() != before;
        if found {
            watch::prune(state, Utc::now());
        }
        found
    });
    match kept {
        Err(e) => {
            tracing::error!(error = %e, "the list couldn't be kept");
            failed()
        }
        Ok(_) if !found => error(StatusCode::NOT_FOUND, "not_found", NO_ENTRY),
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
    }
}

#[derive(Deserialize)]
struct ScanBody {
    range: String,
}

/// Asks every address in a range (a /24 at most, on the customer's own
/// network) what it is. What answers like a printer becomes a suggestion.
async fn scan(State(api): State<Api>, Body(body): Body<ScanBody>) -> Response {
    let hosts = match scan::parse_range(&body.range) {
        Ok(hosts) => hosts,
        Err(why) => {
            let text = match why {
                scan::RangeError::NotParsed => {
                    "Enter a range like 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address."
                }
                scan::RangeError::NotPrivate => {
                    "Only addresses on your local network can be scanned."
                }
                scan::RangeError::TooBig => "Scan at most 256 addresses (a /24) at a time.",
            };
            return error(StatusCode::BAD_REQUEST, "range", text);
        }
    };
    let Ok(_scanning) = api.0.scanning.try_lock() else {
        return error(StatusCode::CONFLICT, "busy", SCAN_RUNNING);
    };
    let report = (api.0.scanner)(hosts).await;
    let found = report
        .found
        .iter()
        .filter(|f| Entry::from_found(f).is_some())
        .count();
    if let Err(e) = api
        .0
        .store
        .update_if(|state| watch::offer(state, &report.found, Utc::now()))
    {
        tracing::error!(error = %e, "what the scan found couldn't be kept");
        return failed();
    }
    Json(json!({ "found": found })).into_response()
}

#[cfg(test)]
mod tests;
