//! A Spoolman-compatible API, so a printer or app that talks to Spoolman can
//! use Rollcall instead: Moonraker (Klipper) and the Snapmaker U1 Extended
//! Firmware, Fluidd and Mainsail through Moonraker, the SpoolPainter NFC
//! app, and SpoolSense (its iPhone app, scanner and middleware).
//!
//! It is served at `/spoolman/<token>/api/v1/...`: the printer is given
//! `<Rollcall's address>/spoolman/<token>` as its Spoolman server, since
//! Spoolman clients send no credentials of their own. The token is a
//! Spoolman token (see `repo::spoolman`), which works nowhere else, and the
//! API acts as the token's account.
//!
//! Only what those clients use is here, in Spoolman's shapes rather than
//! Rollcall's, so it isn't part of Rollcall's own OpenAPI document (see
//! `docs/printers.md`):
//!
//! - `GET /health`, `GET /info`
//! - `GET /spool` (`limit`, `offset`, `sort`, `allow_archived` or
//!   `archived`, `tag`, and the total in `X-Total-Count`), `GET /spool/{id}`
//! - `GET /filament`, `GET /filament/{id}`, `GET /vendor`, `GET /vendor/{id}`:
//!   your filaments and those of the spools shared with you, and their brands
//! - `PUT /spool/{id}/use` with `use_weight` (g) or `use_length` (mm)
//! - `PATCH /spool/{id}` with `extra.card_uids` (the U1 firmware's list of
//!   the spool's NFC tags) or `extra.nfc_id` (SpoolSense's one tag)
//! - Spoolman 0.27's native tags: `tags` on each spool,
//!   `POST /spool/{id}/tag` and `DELETE /spool/{id}/tag/{uid}`
//! - `GET /field/{entity}`, `POST /field/{entity}/{key}` for the custom
//!   fields the U1 firmware and SpoolSense look for (`card_uids`, `nfc_id`,
//!   `tag_format`, `variant`)
//! - `GET /setting/currency`
//! - the WebSocket on `/spool` (Moonraker) and on `/` (Fluidd): it is kept
//!   open and answers, but sends no events.
//!
//! Adding, changing or deleting brands, filaments and spools gets a 400
//! saying to do it in Rollcall.

use crate::{
    AppState,
    auth::hash_secret,
    error::{AppError, AppResult},
    events::{Change, audience},
    logging::mask,
    models::{Finish, MultiColor, Role, SpoolFilter, SpoolStatus, SpoolView, User, color_list},
    ratelimit::{LOGIN_FAILURES, LOGIN_WINDOW, Limiter, client_ip, too_many},
    repo::{
        activity::{self, Action},
        spool_tags,
        spoolman::{self as store, FilamentExtra, ListedFilament, Numbers, Used},
        spools,
    },
    site::Site,
};
use axum::{
    Extension, Json, Router,
    body::{Body, Bytes},
    extract::{
        FromRequestParts, Path, Request, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderValue, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, SecondsFormat, Utc};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde_json::{Map, Value, json};
use std::{cmp::Ordering, collections::HashMap, net::IpAddr, sync::Arc, time::Instant};
use uuid::Uuid;

/// Spoolman tokens start with this, so they're easy to tell from API tokens.
pub const TOKEN_PREFIX: &str = "rcsm_";

/// The Spoolman version `GET /info` gives. 0.27 brought native NFC tags,
/// which this API has: the U1 firmware's `tag_store: native` checks for it.
/// No client changes otherwise at 0.27 (the U1 firmware's default, the
/// `card_uids` field, stays as it was); Fluidd asks for the currency from
/// 0.16 on.
pub const VERSION: &str = "0.27.1";

/// A filament's density when neither it nor its material has one, to turn
/// a length into grams: PLA's.
const DEFAULT_DENSITY: Decimal = Decimal::from_parts(124, 0, 0, false, 2);

const UNKNOWN_TOKEN: &str = "This Spoolman address isn't valid: its token is unknown or was \
                             deleted. Make a new one in Rollcall under Settings › Apps and printers.";

/// The account a Spoolman token belongs to, and the token's hash, for the
/// handlers.
#[derive(Clone)]
struct Caller {
    user: User,
    token_hash: Vec<u8>,
}

/// The routes, to be nested at `/spoolman`. Wrong tokens are counted per
/// address, like failed sign-ins; each router gets its own counts.
pub fn router(state: AppState, site: Site) -> Router {
    let limits = Arc::new(Limiter::<IpAddr>::new(LOGIN_FAILURES, LOGIN_WINDOW));
    Router::new()
        .route("/{token}/api/v1", get(socket))
        .route("/{token}/api/v1/", get(socket))
        .route("/{token}/api/v1/health", get(health))
        .route("/{token}/api/v1/info", get(info))
        .route("/{token}/api/v1/spool", get(list).post(read_only))
        .route(
            "/{token}/api/v1/spool/{id}",
            get(one).patch(patch).delete(read_only),
        )
        .route("/{token}/api/v1/vendor", get(vendors).post(read_only))
        .route(
            "/{token}/api/v1/vendor/{id}",
            get(vendor).patch(read_only).delete(read_only),
        )
        .route("/{token}/api/v1/filament", get(filaments).post(read_only))
        .route(
            "/{token}/api/v1/filament/{id}",
            get(filament).patch(read_only).delete(read_only),
        )
        .route("/{token}/api/v1/spool/{id}/use", put(use_spool))
        .route("/{token}/api/v1/spool/{id}/tag", post(link_tag))
        .route("/{token}/api/v1/spool/{id}/tag/{uid}", delete(unlink_tag))
        .route("/{token}/api/v1/field/{entity}", get(fields))
        .route("/{token}/api/v1/field/{entity}/{key}", post(add_field))
        .route("/{token}/api/v1/setting/{key}", get(setting))
        .route_layer(middleware::from_fn_with_state(
            (state.clone(), limits),
            authorize,
        ))
        .fallback(unknown_path)
        // Layers added later run first: every answer, refusals too, is in
        // Spoolman's shape and counted.
        .layer(middleware::map_response(spoolman_response))
        .layer(middleware::from_fn(note))
        .layer(Extension(Arc::new(site)))
        .layer(middleware::from_fn(crate::metrics::track))
        .with_state(state)
}

/// Middleware: lets a request through only with a Spoolman token in the
/// address, as the token's account. An unknown or deleted token is a 401,
/// the same either way. Only wrong tokens count against the address they
/// come from, and too many get a 429; a right token always goes through,
/// so a printer left with a deleted token doesn't lock out the printers
/// beside it.
async fn authorize(
    State((state, limits)): State<(AppState, Arc<Limiter<IpAddr>>)>,
    mut req: Request,
    next: Next,
) -> Response {
    let token = req
        .uri()
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let ip = client_ip(&req);
    let hash = hash_secret(&token);
    let found = if token.starts_with(TOKEN_PREFIX) && token.len() <= 128 {
        store::token_user(&state.pool, &hash).await
    } else {
        Ok(None)
    };
    match found {
        Ok(Some(user)) => {
            req.extensions_mut().insert(Caller {
                user,
                token_hash: hash,
            });
            next.run(req).await
        }
        Ok(None) => {
            if let Err(wait) = limits.take(ip, Instant::now()) {
                tracing::warn!(%ip, "too many Spoolman API requests with a wrong token");
                return too_many(
                    wait,
                    "Too many requests with a wrong Spoolman token. Try again later.",
                );
            }
            tracing::warn!(%ip, "a Spoolman API request with an unknown token");
            AppError::Unauthorized(UNKNOWN_TOKEN.into()).into_response()
        }
        Err(e) => e.into_response(),
    }
}

/// A request's path without its token, for the log.
fn untokened(path: &str) -> String {
    let rest = path.trim_start_matches('/');
    match rest.split_once('/') {
        Some((_, after)) => format!("/***/{after}"),
        None if rest.is_empty() => "/".into(),
        None => "/***".into(),
    }
}

/// Middleware: at Debug, says what each request asked and what it got,
/// with the reason for a refusal, and never the token.
async fn note(req: Request, next: Next) -> Response {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return next.run(req).await;
    }
    let (method, path) = (req.method().clone(), untokened(req.uri().path()));
    let res = next.run(req).await;
    let status = res.status();
    if !(status.is_client_error() || status.is_server_error()) {
        tracing::debug!("Spoolman API: {method} {path}: {status}");
        return res;
    }
    // A refusal is small and already in Spoolman's shape: read its reason.
    // One that isn't known to be small goes out untouched, without it.
    const MOST: u64 = 64 * 1024;
    let small = http_body::Body::size_hint(res.body())
        .exact()
        .is_some_and(|n| n <= MOST);
    if !small {
        tracing::debug!("Spoolman API: {method} {path}: {status}");
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let bytes = match axum::body::to_bytes(body, MOST as usize).await {
        Ok(b) => b,
        Err(_) => {
            // Cut off while read: what's sent is now empty, so its old
            // length mustn't go with it.
            parts.headers.remove(header::CONTENT_LENGTH);
            Bytes::new()
        }
    };
    let reason = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v["message"].as_str().map(str::to_string))
        .unwrap_or_default();
    tracing::debug!(
        "Spoolman API: {method} {path}: {status}: {}",
        mask::text(&reason)
    );
    Response::from_parts(parts, Body::from(bytes))
}

/// Every answer: an error is `{"message": ...}`, as Spoolman gives it and
/// Moonraker reads it, and nothing is kept by a cache.
async fn spoolman_response(res: Response) -> Response {
    let mut res = if res.status().is_client_error() || res.status().is_server_error() {
        let (mut parts, body) = res.into_parts();
        let bytes = axum::body::to_bytes(body, 64 * 1024)
            .await
            .unwrap_or_default();
        let parsed = serde_json::from_slice::<Value>(&bytes).ok();
        // Already in Spoolman's shape (a 409 naming the spool that has a
        // tag): kept as it is.
        if parsed.as_ref().is_some_and(|v| v["message"].is_string()) {
            parts
                .headers
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return Response::from_parts(parts, Body::from(bytes));
        }
        let message = parsed
            .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| {
                parts
                    .status
                    .canonical_reason()
                    .unwrap_or("That request isn't valid.")
                    .to_string()
            });
        parts.headers.remove(header::CONTENT_LENGTH);
        parts.headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let body = json!({ "message": message }).to_string();
        Response::from_parts(parts, Body::from(body))
    } else {
        res
    };
    res.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    res
}

async fn unknown_path() -> AppError {
    AppError::NotFound("path")
}

/// Adding, changing or deleting brands, filaments and spools, which apps
/// such as SpoolPainter try: Rollcall's own pages do that.
async fn read_only() -> AppError {
    AppError::BadRequest(
        "Rollcall's Spoolman API doesn't add, change or delete brands, filaments or spools \
         (apart from a spool's NFC tags). Do that in Rollcall."
            .into(),
    )
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

async fn health() -> Json<Value> {
    Json(json!({ "status": "healthy" }))
}

async fn info(State(s): State<AppState>) -> Json<Value> {
    let db_type = match s.pool.backend() {
        crate::db::Backend::Postgres => "postgres",
        crate::db::Backend::Sqlite => "sqlite",
        crate::db::Backend::MySql => "mysql",
    };
    Json(json!({
        "version": VERSION,
        "debug_mode": false,
        "automatic_backups": false,
        "data_dir": "",
        "logs_dir": "",
        "backups_dir": "",
        "db_type": db_type,
    }))
}

/// `GET /setting/{key}`: only the currency, which Fluidd shows prices in.
/// Like every Spoolman setting, the value is JSON in a string.
async fn setting(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, key)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    if key != "currency" {
        return Err(AppError::NotFound("setting"));
    }
    let settings = crate::repo::settings::get_settings(&s.pool, me.user.id).await?;
    Ok(Json(json!({
        "value": Value::String(settings.default_currency).to_string(),
        "is_set": true,
        "type": "string",
    })))
}

// ---------------------------------------------------------------------------
// Custom fields
// ---------------------------------------------------------------------------

/// The custom fields there are: the U1 firmware's and SpoolSense's, which
/// Rollcall fills in from what it knows (a spool's NFC tags, a filament's
/// finish). SpoolSense's `tag_format`, `nfc_link` and `active_toolhead`
/// are taken and not kept; `nfc_link` reads `"user"` on a tagged spool.
fn known_fields(entity: &str) -> Option<Vec<Value>> {
    let field = |key: &str, name: &str| {
        json!({
            "key": key,
            "entity_type": entity,
            "name": name,
            "order": 1,
            "field_type": "text",
            "default_value": "\"\"",
        })
    };
    match entity {
        "spool" => Some(vec![
            field("card_uids", "Card UIDs"),
            field("nfc_id", "nfc_id"),
            field("tag_format", "tag_format"),
            field("nfc_link", "nfc_link"),
            field("active_toolhead", "active_toolhead"),
        ]),
        "filament" => Some(vec![field("variant", "Variant")]),
        "vendor" => Some(Vec::new()),
        _ => None,
    }
}

async fn fields(Path((_, entity)): Path<(String, String)>) -> AppResult<Json<Vec<Value>>> {
    known_fields(&entity)
        .map(Json)
        .ok_or(AppError::NotFound("entity type"))
}

/// `POST /field/{entity}/{key}`: a field that is already there (the U1
/// firmware and SpoolSense add their fields when they're missing) is left
/// as it is. Others can't be added.
async fn add_field(
    Path((_, entity, key)): Path<(String, String, String)>,
) -> AppResult<Json<Vec<Value>>> {
    let list = known_fields(&entity).ok_or(AppError::NotFound("entity type"))?;
    if list.iter().any(|f| f["key"] == key.as_str()) {
        return Ok(Json(list));
    }
    Err(AppError::BadRequest(format!(
        "Rollcall can't add the custom field {key}: its Spoolman API has only card_uids, \
         nfc_id, tag_format, nfc_link and active_toolhead on spools and variant on filaments."
    )))
}

// ---------------------------------------------------------------------------
// Spools
// ---------------------------------------------------------------------------

/// What `GET /spool` takes.
#[derive(Debug, Default, PartialEq)]
struct ListQuery {
    limit: Option<usize>,
    offset: usize,
    sort: Vec<(Vec<String>, bool)>,
    allow_archived: bool,
    tag: Option<String>,
}

/// The fields of a spool, for `sort`.
const SPOOL_FIELDS: &[&str] = &[
    "id",
    "registered",
    "first_used",
    "last_used",
    "filament",
    "price",
    "remaining_weight",
    "initial_weight",
    "spool_weight",
    "used_weight",
    "remaining_length",
    "used_length",
    "location",
    "lot_nr",
    "comment",
    "archived",
    "extra",
];

/// A yes or no in a query, as Spoolman (FastAPI) reads one.
fn yes_no(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Reads the query of `GET /spool`. Spoolman's other filters aren't here,
/// and are refused rather than ignored (as Spoolman ignores unknown ones),
/// so no client takes a list for filtered when it isn't.
fn list_query(raw: Option<&str>) -> AppResult<ListQuery> {
    let mut out = ListQuery::default();
    for (k, v) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        let bad = |what: &str| AppError::BadRequest(format!("{k}={v}: {what}"));
        match k.as_ref() {
            "limit" => out.limit = Some(v.parse().map_err(|_| bad("not a whole number"))?),
            "offset" => out.offset = v.parse().map_err(|_| bad("not a whole number"))?,
            "allow_archived" => {
                out.allow_archived = yes_no(&v).ok_or_else(|| bad("not true or false"))?
            }
            // Not one of Spoolman's filters (it ignores what it doesn't
            // know), but the SpoolSense scanner sends archived=false: read
            // as allow_archived, so false is the default list.
            "archived" => {
                out.allow_archived = yes_no(&v).ok_or_else(|| bad("not true or false"))?
            }
            "tag" => {
                out.tag = Some(spool_tags::normalize(&v).ok_or_else(|| bad("not a UID in hex"))?)
            }
            "sort" => {
                for item in v.split(',').map(str::trim).filter(|i| !i.is_empty()) {
                    let (field, dir) = item.split_once(':').unwrap_or((item, "asc"));
                    let path: Vec<String> = field.split('.').map(str::to_string).collect();
                    if !SPOOL_FIELDS.contains(&path[0].as_str()) {
                        return Err(bad(&format!("can't sort by {field}")));
                    }
                    let asc = match dir.to_ascii_lowercase().as_str() {
                        "asc" => true,
                        "desc" => false,
                        _ => return Err(bad("sort by field:asc or field:desc")),
                    };
                    out.sort.push((path, asc));
                }
            }
            other => {
                return Err(AppError::BadRequest(format!(
                    "Rollcall's Spoolman API doesn't filter spools by {other}. It takes \
                     limit, offset, sort, allow_archived, archived and tag."
                )));
            }
        }
    }
    Ok(out)
}

/// What sits at a dotted path in a spool's JSON.
fn at<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, key| v.get(key))
}

/// Two values of one field, in order: numbers by size, text without case,
/// and a missing value last.
fn compare(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    let a = a.filter(|v| !v.is_null());
    let b = b.filter(|v| !v.is_null());
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x
            .as_f64()
            .partial_cmp(&y.as_f64())
            .unwrap_or(Ordering::Equal),
        (Some(Value::String(x)), Some(Value::String(y))) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// Puts the spools in the order `sort` asks for, then by id.
fn sort_spools(spools: &mut [Value], sort: &[(Vec<String>, bool)]) {
    spools.sort_by(|a, b| {
        for (path, asc) in sort {
            let o = compare(at(a, path), at(b, path));
            let o = if *asc { o } else { o.reverse() };
            if o != Ordering::Equal {
                return o;
            }
        }
        a["id"].as_i64().cmp(&b["id"].as_i64())
    });
}

/// A spool Spoolman would call archived: one used up or archived in
/// Rollcall, which a printer's list leaves out unless asked.
fn archived(s: &SpoolView) -> bool {
    matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived)
}

fn is_upgrade(req: &Request) -> bool {
    req.headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

/// `GET /spool`: the spools the account can see, or, asked to upgrade, the
/// WebSocket Moonraker listens on.
async fn list(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    if is_upgrade(&req) {
        return Ok(upgrade(s, me, req).await);
    }
    let query = list_query(req.uri().query())?;
    // Used-up and archived spools are left out by the query itself unless
    // asked for: on a long-running install they are most of the list.
    let filter = SpoolFilter {
        include_empty: query.allow_archived,
        ..SpoolFilter::default()
    };
    let mut found: Vec<SpoolView> = spools::list_spools(&s.pool, me.user.id, &filter)
        .await?
        .into_iter()
        .filter(|sp| query.allow_archived || !archived(sp))
        .filter(|sp| query.tag.as_ref().is_none_or(|t| sp.tag_uids.contains(t)))
        .collect();
    let total = found.len();
    let (offset, limit) = (query.offset, query.limit.unwrap_or(usize::MAX));
    let by_number = query
        .sort
        .iter()
        .all(|(path, _)| path.len() == 1 && path[0] == "id");
    let page: Vec<Value> = if by_number {
        // In Spoolman's own order, by number: only the page is shaped.
        let ids: Vec<Uuid> = found.iter().map(|sp| sp.id).collect();
        let numbers = store::numbers(&s.pool, &ids, &[], &[]).await?;
        found.sort_by_key(|sp| numbers.spools.get(&sp.id).copied());
        if query.sort.first().is_some_and(|(_, asc)| !asc) {
            found.reverse();
        }
        let page: Vec<SpoolView> = found.into_iter().skip(offset).take(limit).collect();
        shape(&s, &page).await?
    } else {
        let mut shaped = shape(&s, &found).await?;
        sort_spools(&mut shaped, &query.sort);
        shaped.into_iter().skip(offset).take(limit).collect()
    };
    let mut res = Json(page).into_response();
    res.headers_mut()
        .insert("x-total-count", HeaderValue::from(total));
    Ok(res)
}

/// The spool a number in the address stands for, as `me` sees it.
async fn spool_by_number(s: &AppState, me: &Caller, number: &str) -> AppResult<SpoolView> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("spool"))?;
    let id = store::spool_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    spools::get_spool(&s.pool, me.user.id, id).await
}

async fn one_shaped(s: &AppState, spool: &SpoolView) -> AppResult<Json<Value>> {
    shape(s, std::slice::from_ref(spool))
        .await?
        .pop()
        .map(Json)
        .ok_or(AppError::NotFound("spool"))
}

/// `GET /spool/{id}`. Asked to upgrade, the WebSocket, as on `/spool`.
async fn one(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    let (mut parts, body) = req.into_parts();
    let Path((_, number)) = Path::<(String, String)>::from_request_parts(&mut parts, &s)
        .await
        .map_err(|_| AppError::NotFound("spool"))?;
    let spool = spool_by_number(&s, &me, &number).await?;
    let req = Request::from_parts(parts, body);
    if is_upgrade(&req) {
        return Ok(upgrade(s, me, req).await);
    }
    Ok(one_shaped(&s, &spool).await?.into_response())
}

// ---------------------------------------------------------------------------
// Filaments and vendors (brands)
// ---------------------------------------------------------------------------

/// The filaments the caller sees (only `only`, when given) and their
/// numbers, numbering what has none yet.
async fn listed(
    s: &AppState,
    me: &Caller,
    only: Option<Uuid>,
) -> AppResult<(Vec<ListedFilament>, Numbers)> {
    let list = store::listed_filaments(&s.pool, me.user.id, only).await?;
    let ids: Vec<Uuid> = list.iter().map(|f| f.id).collect();
    let brands: Vec<Uuid> = list.iter().map(|f| f.brand_id).collect();
    let numbers = store::numbers(&s.pool, &[], &ids, &brands).await?;
    Ok((list, numbers))
}

fn colors_of(f: &ListedFilament) -> Vec<String> {
    color_list(
        f.color_hex.as_ref(),
        f.color_hex_secondary.as_ref(),
        &f.extra_color_hexes,
    )
}

/// The filaments in Spoolman's shape, by number.
fn shaped_filaments(list: &[ListedFilament], n: &Numbers) -> Vec<Value> {
    let mut out: Vec<(i64, Value)> = list
        .iter()
        .filter_map(|f| {
            let number = *n.filaments.get(&f.id)?;
            let colors = colors_of(f);
            Some((number, filament_json(&FilamentFacts::listed(f, &colors), n)))
        })
        .collect();
    out.sort_by_key(|(number, _)| *number);
    out.into_iter().map(|(_, v)| v).collect()
}

/// The brands of those filaments, once each, by number.
fn shaped_vendors(list: &[ListedFilament], n: &Numbers) -> Vec<(i64, Value)> {
    let mut out: Vec<(i64, Value)> = Vec::new();
    for f in list {
        let Some(&number) = n.vendors.get(&f.brand_id) else {
            continue;
        };
        if out.iter().any(|(seen, _)| *seen == number) {
            continue;
        }
        out.push((number, vendor_json(&FilamentFacts::listed(f, &[]), n)));
    }
    out.sort_by_key(|(number, _)| *number);
    out
}

/// `GET /filament`: your filaments and those of the spools shared with you.
async fn filaments(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
) -> AppResult<Json<Vec<Value>>> {
    let (list, n) = listed(&s, &me, None).await?;
    Ok(Json(shaped_filaments(&list, &n)))
}

/// `GET /filament/{id}`.
async fn filament(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("filament"))?;
    let id = store::filament_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("filament"))?;
    let (list, n) = listed(&s, &me, Some(id)).await?;
    shaped_filaments(&list, &n)
        .pop()
        .map(Json)
        .ok_or(AppError::NotFound("filament"))
}

/// `GET /vendor`: the brands of the filaments you see.
async fn vendors(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
) -> AppResult<Json<Vec<Value>>> {
    let (list, n) = listed(&s, &me, None).await?;
    Ok(Json(
        shaped_vendors(&list, &n)
            .into_iter()
            .map(|(_, v)| v)
            .collect(),
    ))
}

/// `GET /vendor/{id}`: a brand of a filament you see.
async fn vendor(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("vendor"))?;
    store::brand_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("vendor"))?;
    let (list, n) = listed(&s, &me, None).await?;
    shaped_vendors(&list, &n)
        .into_iter()
        .find(|(seen, _)| *seen == number)
        .map(|(_, v)| Json(v))
        .ok_or(AppError::NotFound("vendor"))
}

/// A view-only account looks and changes nothing.
fn check_write(me: &Caller) -> AppResult<()> {
    if me.user.role == Role::Viewer {
        return Err(AppError::Forbidden(
            "This account is view only, so it can't change anything.".into(),
        ));
    }
    Ok(())
}

/// A JSON object from the body, whatever its Content-Type says: not every
/// client sends one.
fn object(body: &Bytes) -> AppResult<Map<String, Value>> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(AppError::BadRequest(
            "The request body isn't a JSON object.".into(),
        )),
    }
}

/// A number in the body, if it's there and not null.
fn number(body: &Map<String, Value>, key: &str) -> AppResult<Option<f64>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(AppError::BadRequest(format!("{key} isn't a number."))),
    }
}

/// The most one report may say was used: 100 kg, or 100 km. Far more than
/// any spool, and small enough that working out the grams can't overflow.
const MAX_USE_G: Decimal = Decimal::from_parts(100_000, 0, 0, false, 0);
const MAX_USE_MM: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);

/// At most this many NFC cards on one spool, set at once.
const MAX_CARDS: usize = 20;

/// Grams in `length_mm` of filament: its length times its cross-section,
/// times its density, as Spoolman works it out.
pub fn grams_of_length(
    length_mm: Decimal,
    diameter_mm: Decimal,
    density_g_cm3: Decimal,
) -> Option<Decimal> {
    let r = diameter_mm / Decimal::TWO;
    let mm3 = length_mm
        .checked_mul(Decimal::PI)?
        .checked_mul(r)?
        .checked_mul(r)?;
    density_g_cm3
        .checked_mul(mm3)?
        .checked_div(Decimal::ONE_THOUSAND)
}

/// `PUT /spool/{id}/use`: the filament a printer used, by weight (g) or by
/// length (mm), which comes off the spool, never below 0. Not for a spool in
/// a printer Rollcall follows: Rollcall logs that printer's prints itself,
/// so the report is left out rather than counted twice.
async fn use_spool(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let body = object(&body)?;
    let (weight, length) = (number(&body, "use_weight")?, number(&body, "use_length")?);
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    let to_dec = |v: f64, what: &str, max: Decimal| {
        let d = Decimal::try_from(v)
            .ok()
            .filter(|d| *d >= Decimal::ZERO)
            .ok_or_else(|| AppError::BadRequest(format!("{what} must be 0 or more.")))?;
        if d > max {
            return Err(AppError::BadRequest(format!(
                "{what} can be at most {max}: that's more filament than a spool holds."
            )));
        }
        Ok(d)
    };
    tracing::debug!(
        "Spoolman API: account {} reports using {} on spool {number_text} ({})",
        me.user.id,
        match (weight, length) {
            (Some(w), _) => format!("{w} g"),
            (_, Some(l)) => format!("{l} mm"),
            _ => "nothing".into(),
        },
        spool.id
    );
    let grams = match (weight, length) {
        (Some(_), Some(_)) => {
            return Err(AppError::BadRequest(
                "Only specify either use_weight or use_length.".into(),
            ));
        }
        (None, None) => {
            return Err(AppError::BadRequest(
                "Either use_weight or use_length must be specified.".into(),
            ));
        }
        (Some(w), None) => to_dec(w, "use_weight", MAX_USE_G)?,
        (None, Some(l)) => grams_of_length(
            to_dec(l, "use_length", MAX_USE_MM)?,
            spool.diameter_mm,
            spool
                .density_g_cm3
                .filter(|d| *d > Decimal::ZERO)
                .unwrap_or(DEFAULT_DENSITY),
        )
        .ok_or_else(|| AppError::BadRequest("use_length is too large.".into()))?,
    };
    if !grams.is_zero() {
        let used = store::use_filament(&s.pool, me.user.id, spool.id, grams.round_dp(6)).await?;
        if used == Used::Started {
            let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
            activity::spool(
                &s.pool,
                Some(me.user.id),
                &after,
                Action::Weight,
                Some("a printer started using it, as it reported through the Spoolman API".into()),
            )
            .await;
            announce(&s, me.user.id).await;
        }
    }
    let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
    one_shaped(&s, &after).await
}

/// Open pages of the accounts that see the spools reload them.
async fn announce(s: &AppState, me: Uuid) {
    match audience(&s.pool, me).await {
        Ok(users) => s.events.send(Change {
            topic: "spools".into(),
            client: None,
            users,
        }),
        Err(e) => tracing::warn!("the Spoolman API's change wasn't announced: {e}"),
    }
}

/// The UIDs in a `card_uids` value: JSON text holding a comma-separated
/// list (`"\"04A1B2,AABBCCDD\""`), or the list itself, which clients take
/// too. Each is normalized; one that isn't hex is refused.
pub fn card_uids(value: &Value) -> AppResult<Vec<String>> {
    let text = match value {
        Value::Null => String::new(),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::String(inner)) => inner,
            _ => s.clone(),
        },
        _ => {
            return Err(AppError::BadRequest(
                "extra.card_uids is text: the UIDs, separated by commas, as JSON.".into(),
            ));
        }
    };
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(',').map(str::trim).filter(|u| !u.is_empty()) {
        let uid = spool_tags::normalize(raw)
            .ok_or_else(|| AppError::BadRequest(format!("The card UID {raw} isn't in hex.")))?;
        if !out.contains(&uid) {
            out.push(uid);
        }
    }
    if out.len() > MAX_CARDS {
        return Err(AppError::BadRequest(format!(
            "A spool can have at most {MAX_CARDS} NFC cards."
        )));
    }
    Ok(out)
}

/// `PATCH /spool/{id}`: only a spool's NFC tags, in `extra`.
///
/// - `card_uids`, which the U1 firmware writes, is the whole list: it
///   becomes the spool's tags.
/// - `nfc_id`, which SpoolSense writes, is one tag: it's linked to the
///   spool and becomes the newest, which `nfc_id` shows; empty takes that
///   one off, and null changes nothing.
/// - `tag_format`, `nfc_link` and `active_toolhead`, which SpoolSense
///   writes beside it (its scanner sends back every extra it read), are
///   taken and not kept.
///
/// With both, `card_uids` comes first and `nfc_id` is then linked, in one
/// change: if either is refused, neither is saved. A tag on another of the
/// owner's spools moves here, and one on a spool the account can't change
/// is refused (403), as with `POST /api/spools/{id}/tags`. A spool has at
/// most 20 tags. Anything else is refused rather than ignored.
async fn patch(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    tracing::trace!(
        "Spoolman API: PATCH spool {number_text}: {}",
        mask::bytes(&body)
    );
    let body = object(&body)?;
    let only = "Rollcall's Spoolman API changes only a spool's NFC tags (extra.card_uids or \
                extra.nfc_id). Change the rest in Rollcall.";
    if body.keys().any(|k| k != "extra") {
        return Err(AppError::BadRequest(only.into()));
    }
    let (uids, nfc) = match body.get("extra") {
        None | Some(Value::Null) => (None, None),
        Some(Value::Object(extra)) => {
            if extra.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "card_uids" | "nfc_id" | "tag_format" | "nfc_link" | "active_toolhead"
                )
            }) {
                return Err(AppError::BadRequest(only.into()));
            }
            let uids = extra.get("card_uids").map(card_uids).transpose()?;
            let nfc = match extra.get("nfc_id") {
                None | Some(Value::Null) => None,
                Some(v) => Some(nfc_id(v)?),
            };
            (uids, nfc)
        }
        Some(_) => {
            return Err(AppError::BadRequest("extra isn't an object.".into()));
        }
    };
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    let change = store::TagChange {
        list: uids,
        newest: nfc,
    };
    tracing::debug!(
        "Spoolman API: account {} changes spool {number_text} ({}): card_uids {:?}, nfc_id {:?}",
        me.user.id,
        spool.id,
        change.list,
        change.newest
    );
    if change.list.is_some() || change.newest.is_some() {
        store::change_tags(&s.pool, me.user.id, spool.id, &change, MAX_CARDS).await?;
        announce(&s, me.user.id).await;
    }
    let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
    one_shaped(&s, &after).await
}

/// The UID in an `nfc_id` value, which SpoolSense writes as JSON text
/// (`"\"04A2B3C4\""`), normalized; None for an empty one (`"\"\""`). It
/// holds one tag. Text that isn't JSON is refused, as Spoolman refuses an
/// extra that isn't, rather than read as empty.
fn nfc_id(value: &Value) -> AppResult<Option<String>> {
    let bad = || AppError::BadRequest("extra.nfc_id is one UID in hex, as JSON text.".into());
    let inner = match value {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::String(inner)) => inner,
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    let inner = inner.trim();
    if inner.is_empty() {
        return Ok(None);
    }
    if inner.contains(',') {
        return Err(AppError::BadRequest(
            "extra.nfc_id holds one UID; use card_uids for a list.".into(),
        ));
    }
    spool_tags::normalize(inner).map(Some).ok_or_else(bad)
}

/// A native tag as Spoolman shows it: its UID and when it was linked.
/// Rollcall keeps no tag format, so `format` is left out, as Spoolman
/// leaves it out when it has none.
fn tag_json(uid: &str, added: DateTime<Utc>) -> Value {
    json!({ "uid": uid, "added": time(added) })
}

/// `POST /spool/{id}/tag` with `{"uid", "format"}`: links the tag (201
/// with it). Already on this spool, nothing changes. On another spool the
/// account can change: 409 with that spool's number, as Spoolman answers,
/// so the app can offer to move it; on one it can't change: 403.
async fn link_tag(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Response> {
    let body = object(&body)?;
    let raw = match body.get("uid") {
        Some(Value::String(u)) => u.clone(),
        _ => {
            return Err(AppError::BadRequest(
                "uid is the tag's UID in hex, as text.".into(),
            ));
        }
    };
    let uid = spool_tags::normalize(&raw).ok_or_else(|| {
        AppError::BadRequest(format!(
            "\"{raw}\" is not a valid tag UID. A UID must be hexadecimal."
        ))
    })?;
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    if !spool.tag_uids.contains(&uid) && spool.tag_uids.len() >= MAX_CARDS {
        return Err(AppError::BadRequest(format!(
            "A spool can have at most {MAX_CARDS} NFC cards."
        )));
    }
    match spool_tags::link(&s.pool, me.user.id, spool.id, &uid, false).await {
        Ok(_) => {}
        Err(AppError::Ask {
            code: "tag_on_other_spool",
            message,
            data,
        }) => {
            let other = data["spool"]["id"]
                .as_str()
                .and_then(|i| i.parse::<Uuid>().ok());
            let number = match other {
                Some(other) => store::numbers(&s.pool, &[other], &[], &[])
                    .await?
                    .spools
                    .get(&other)
                    .copied(),
                None => None,
            };
            tracing::debug!(
                "Spoolman API: tag {uid} is on spool {number:?}, not spool {number_text}; not moved"
            );
            let body = json!({ "message": message, "spool_id": number });
            return Ok((axum::http::StatusCode::CONFLICT, Json(body)).into_response());
        }
        Err(e) => return Err(e),
    }
    tracing::debug!(
        "Spoolman API: account {} linked tag {uid} to spool {number_text} ({})",
        me.user.id,
        spool.id
    );
    announce(&s, me.user.id).await;
    let added = store::tag_times(&s.pool, &[spool.id])
        .await?
        .get(&(spool.id, uid.clone()))
        .copied()
        .unwrap_or_else(Utc::now);
    Ok((axum::http::StatusCode::CREATED, Json(tag_json(&uid, added))).into_response())
}

/// `DELETE /spool/{id}/tag/{uid}`: takes the tag off the spool (204), the
/// UID matched in any spelling. Not a UID: 400; not on the spool: 404.
async fn unlink_tag(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text, uid)): Path<(String, String, String)>,
) -> AppResult<axum::http::StatusCode> {
    let uid = spool_tags::normalize(&uid).ok_or_else(|| {
        AppError::BadRequest(format!(
            "\"{uid}\" is not a valid tag UID. A UID must be hexadecimal."
        ))
    })?;
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    spool_tags::unlink(&s.pool, me.user.id, spool.id, &uid).await?;
    tracing::debug!(
        "Spoolman API: account {} took tag {uid} off spool {number_text} ({})",
        me.user.id,
        spool.id
    );
    announce(&s, me.user.id).await;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Spools in Spoolman's shape
// ---------------------------------------------------------------------------

fn time(t: DateTime<Utc>) -> Value {
    Value::String(t.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn num(d: Decimal) -> Value {
    d.to_f64().map_or(Value::Null, Value::from)
}

/// Puts `key` in `m` unless the value is missing: Spoolman leaves out the
/// fields it has no value for.
fn set(m: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    if let Some(v) = v.filter(|v| !v.is_null()) {
        m.insert(key.into(), v);
    }
}

/// A color as Spoolman keeps it: six (or eight) hex digits, no `#`.
fn hex(c: &str) -> Option<String> {
    let c = c.trim().trim_start_matches('#').to_ascii_uppercase();
    (matches!(c.len(), 6 | 8) && c.chars().all(|ch| ch.is_ascii_hexdigit())).then_some(c)
}

/// One temperature from a range: its middle, or the end there is.
fn temp(lo: Option<i16>, hi: Option<i16>) -> Option<Value> {
    match (lo, hi) {
        (Some(a), Some(b)) => Some(Value::from((i32::from(a) + i32::from(b)) / 2)),
        (Some(t), None) | (None, Some(t)) => Some(Value::from(t)),
        (None, None) => None,
    }
}

/// A finish as the subtype slicers and the U1 name it ("PLA Silk"), as on
/// the OpenSpool tags Rollcall writes.
fn variant(finish: Option<Finish>) -> Option<&'static str> {
    use crate::models::Finish::*;
    Some(match finish? {
        Glossy => "Basic",
        Matte => "Matte",
        Silk => "Silk",
        Translucent => "Translucent",
        Sparkle => "Sparkle",
        Glow => "Glow",
        Marble => "Marble",
        Wood => "Wood",
        Carbon => "CF",
    })
}

/// Millimetres of filament in `grams`.
fn length_mm(grams: Decimal, s: &SpoolView) -> Option<Value> {
    let per_mm = grams_of_length(
        Decimal::ONE,
        s.diameter_mm,
        s.density_g_cm3.filter(|d| *d > Decimal::ZERO)?,
    )?;
    (per_mm > Decimal::ZERO).then(|| num((grams.max(Decimal::ZERO) / per_mm).round_dp(1)))
}

/// What Spoolman shows of a filament, from a spool's filament or from the
/// filament list, so the two always match.
struct FilamentFacts<'a> {
    id: Uuid,
    registered: Option<DateTime<Utc>>,
    brand_id: Uuid,
    brand_name: &'a str,
    brand_registered: Option<DateTime<Utc>>,
    material_code: &'a str,
    product_name: Option<&'a str>,
    color_name: &'a str,
    color_hexes: &'a [String],
    color_hex: Option<&'a str>,
    multi_color: Option<MultiColor>,
    finish: Option<Finish>,
    diameter_mm: Decimal,
    density_g_cm3: Option<Decimal>,
    weight: Option<Decimal>,
    spool_weight: Option<Decimal>,
    extruder_temp: Option<Value>,
    bed_temp: Option<Value>,
}

impl<'a> FilamentFacts<'a> {
    /// A spool's filament. Its weight falls back on the spool's.
    fn of_spool(s: &'a SpoolView, extra: Option<&FilamentExtra>) -> Self {
        Self {
            id: s.filament_id,
            registered: extra.map(|e| e.created_at),
            brand_id: s.brand_id,
            brand_name: &s.brand_name,
            brand_registered: extra.map(|e| e.brand_created_at),
            material_code: &s.material_code,
            product_name: s.product_name.as_deref(),
            color_name: &s.color_name,
            color_hexes: &s.color_hexes,
            color_hex: s.color_hex.as_deref(),
            multi_color: s.multi_color,
            finish: s.finish,
            diameter_mm: s.diameter_mm,
            density_g_cm3: s.density_g_cm3,
            weight: Some(
                extra
                    .and_then(|e| e.nominal_weight_g)
                    .unwrap_or(s.spool_weight_g),
            ),
            spool_weight: extra.and_then(|e| e.typical_tare_g).or(s.tare_weight_g),
            extruder_temp: extra.and_then(|e| temp(e.nozzle_temp_min_c, e.nozzle_temp_max_c)),
            bed_temp: extra.and_then(|e| temp(e.bed_temp_min_c, e.bed_temp_max_c)),
        }
    }

    /// A filament from the list, with its colors worked out in `colors`.
    fn listed(f: &'a ListedFilament, colors: &'a [String]) -> Self {
        Self {
            id: f.id,
            registered: Some(f.created_at),
            brand_id: f.brand_id,
            brand_name: &f.brand_name,
            brand_registered: Some(f.brand_created_at),
            material_code: &f.material_code,
            product_name: f.product_name.as_deref(),
            color_name: &f.color_name,
            color_hexes: colors,
            color_hex: f.color_hex.as_deref(),
            multi_color: f.multi_color,
            finish: f.finish,
            diameter_mm: f.diameter_mm,
            density_g_cm3: f.density_g_cm3,
            weight: f.nominal_weight_g,
            spool_weight: f.typical_tare_g,
            extruder_temp: temp(f.nozzle_temp_min_c, f.nozzle_temp_max_c),
            bed_temp: temp(f.bed_temp_min_c, f.bed_temp_max_c),
        }
    }
}

/// A brand as Spoolman shows a vendor.
fn vendor_json(f: &FilamentFacts, n: &Numbers) -> Value {
    let mut vendor = Map::new();
    set(
        &mut vendor,
        "id",
        n.vendors.get(&f.brand_id).map(|i| json!(i)),
    );
    set(&mut vendor, "registered", f.brand_registered.map(time));
    vendor.insert("name".into(), json!(f.brand_name));
    vendor.insert("extra".into(), json!({}));
    Value::Object(vendor)
}

fn filament_json(f: &FilamentFacts, n: &Numbers) -> Value {
    let mut m = Map::new();
    set(&mut m, "id", n.filaments.get(&f.id).map(|i| json!(i)));
    set(&mut m, "registered", f.registered.map(time));
    let name = match f.product_name {
        Some(p) if !p.trim().is_empty() => format!("{} {}", p.trim(), f.color_name),
        _ => f.color_name.to_string(),
    };
    m.insert("name".into(), json!(name.trim()));
    m.insert("vendor".into(), vendor_json(f, n));
    m.insert("material".into(), json!(f.material_code));
    m.insert(
        "density".into(),
        num(f
            .density_g_cm3
            .filter(|d| *d > Decimal::ZERO)
            .unwrap_or(DEFAULT_DENSITY)),
    );
    m.insert("diameter".into(), num(f.diameter_mm));
    set(&mut m, "weight", f.weight.map(num));
    set(&mut m, "spool_weight", f.spool_weight.map(num));
    set(&mut m, "settings_extruder_temp", f.extruder_temp.clone());
    set(&mut m, "settings_bed_temp", f.bed_temp.clone());
    let colors: Vec<String> = f.color_hexes.iter().filter_map(|c| hex(c)).collect();
    set(
        &mut m,
        "color_hex",
        colors
            .first()
            .cloned()
            .or_else(|| f.color_hex.and_then(hex))
            .map(Value::String),
    );
    if colors.len() > 1 {
        m.insert("multi_color_hexes".into(), json!(colors.join(",")));
        set(
            &mut m,
            "multi_color_direction",
            f.multi_color.map(|c| {
                json!(match c {
                    MultiColor::Coextruded => "coaxial",
                    MultiColor::Gradient => "longitudinal",
                })
            }),
        );
    }
    let mut fextra = Map::new();
    if let Some(v) = variant(f.finish) {
        fextra.insert("variant".into(), json!(Value::String(v.into()).to_string()));
    }
    m.insert("extra".into(), Value::Object(fextra));
    // Spoolman 0.27 can tag a filament itself; Rollcall tags spools only.
    m.insert("tags".into(), json!([]));
    Value::Object(m)
}

/// One spool as Spoolman shows it. An entry of several spools is shown as
/// one, with its totals.
fn spool_json(
    s: &SpoolView,
    n: &Numbers,
    extra: Option<&FilamentExtra>,
    last_used: Option<DateTime<Utc>>,
    tag_times: &HashMap<(Uuid, String), DateTime<Utc>>,
) -> Option<Value> {
    let id = *n.spools.get(&s.id)?;
    let used = (s.initial_weight_g - s.remaining_weight_g).max(Decimal::ZERO);
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("registered".into(), time(s.created_at));
    set(&mut m, "first_used", s.opened_at.map(time));
    set(&mut m, "last_used", last_used.map(time));
    m.insert(
        "filament".into(),
        filament_json(&FilamentFacts::of_spool(s, extra), n),
    );
    set(&mut m, "price", s.purchase_price.map(num));
    m.insert("remaining_weight".into(), num(s.remaining_weight_g));
    m.insert("initial_weight".into(), num(s.initial_weight_g));
    set(&mut m, "spool_weight", s.tare_weight_g.map(num));
    m.insert("used_weight".into(), num(used));
    set(
        &mut m,
        "remaining_length",
        length_mm(s.remaining_weight_g, s),
    );
    m.insert(
        "used_length".into(),
        length_mm(used, s).unwrap_or_else(|| json!(0)),
    );
    set(
        &mut m,
        "location",
        s.location_name.clone().map(Value::String),
    );
    set(&mut m, "lot_nr", s.lot_number.clone().map(Value::String));
    set(&mut m, "comment", s.notes.clone().map(Value::String));
    m.insert("archived".into(), json!(archived(s)));
    let mut extra_map = Map::new();
    if !s.tag_uids.is_empty() {
        // Spoolman keeps each extra value as JSON, so the list is a JSON
        // string inside the string, as the U1 firmware writes it.
        extra_map.insert(
            "card_uids".into(),
            json!(Value::String(s.tag_uids.join(",")).to_string()),
        );
        // SpoolSense's field holds one tag: the newest, which its scanner
        // links last and then looks the spool up by.
        if let Some(newest) = s.tag_uids.last() {
            extra_map.insert(
                "nfc_id".into(),
                json!(Value::String(newest.clone()).to_string()),
            );
        }
        // Every tag in Rollcall was linked by someone on purpose: to the
        // scanner, a spool linked by its user, which it never archives or
        // points at another tag on its own.
        extra_map.insert("nfc_link".into(), json!("\"user\""));
    }
    m.insert("extra".into(), Value::Object(extra_map));
    let tags: Vec<Value> = s
        .tag_uids
        .iter()
        .map(|uid| {
            let added = tag_times
                .get(&(s.id, uid.clone()))
                .copied()
                .unwrap_or(s.created_at);
            tag_json(uid, added)
        })
        .collect();
    m.insert("tags".into(), Value::Array(tags));
    Some(Value::Object(m))
}

/// The spools in Spoolman's shape, numbering what has no number yet.
async fn shape(s: &AppState, list: &[SpoolView]) -> AppResult<Vec<Value>> {
    let ids: Vec<Uuid> = list.iter().map(|x| x.id).collect();
    let filaments: Vec<Uuid> = list.iter().map(|x| x.filament_id).collect();
    let brands: Vec<Uuid> = list.iter().map(|x| x.brand_id).collect();
    let numbers = store::numbers(&s.pool, &ids, &filaments, &brands).await?;
    let extras: HashMap<Uuid, FilamentExtra> = store::filament_extras(&s.pool, &filaments).await?;
    let last = store::last_used(&s.pool, &ids).await?;
    let tag_times = store::tag_times(&s.pool, &ids).await?;
    Ok(list
        .iter()
        .filter_map(|x| {
            spool_json(
                x,
                &numbers,
                extras.get(&x.filament_id),
                last.get(&x.id).copied(),
                &tag_times,
            )
        })
        .collect())
}

// ---------------------------------------------------------------------------
// The WebSocket
// ---------------------------------------------------------------------------

/// How often an open socket checks its token is still there, and pings.
const SOCKET_CHECK: std::time::Duration = std::time::Duration::from_secs(30);

/// `GET /` asked to upgrade: the socket Fluidd opens. Not asked, there's
/// nothing here.
async fn socket(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    if !is_upgrade(&req) {
        return Err(AppError::NotFound("path"));
    }
    Ok(upgrade(s, me, req).await)
}

async fn upgrade(s: AppState, me: Caller, req: Request) -> Response {
    let (mut parts, _) = req.into_parts();
    match WebSocketUpgrade::from_request_parts(&mut parts, &s).await {
        Ok(ws) => ws.on_upgrade(move |socket| run_socket(socket, s, me.token_hash)),
        Err(rejection) => rejection.into_response(),
    }
}

/// Keeps a socket open: Moonraker reports filament use only while it has
/// one. A text message gets Spoolman's `{"status": "healthy"}`, pings are
/// answered, and the socket is closed when its token is deleted or the
/// server shuts down. No change events are sent: Moonraker finds a deleted
/// spool when its next report gets a 404.
async fn run_socket(mut ws: WebSocket, s: AppState, token_hash: Vec<u8>) {
    let mut check = tokio::time::interval(SOCKET_CHECK);
    check.tick().await;
    loop {
        tokio::select! {
            msg = ws.recv() => match msg {
                Some(Ok(Message::Text(_))) => {
                    let healthy = Message::Text(r#"{"status":"healthy"}"#.into());
                    if ws.send(healthy).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            _ = check.tick() => {
                match store::token_user(&s.pool, &token_hash).await {
                    Ok(Some(_)) => {
                        if ws.send(Message::Ping(Bytes::new())).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = ws
                            .send(Message::Close(Some(CloseFrame {
                                code: 1008,
                                reason: "The Spoolman token was deleted.".into(),
                            })))
                            .await;
                        break;
                    }
                    Err(e) => tracing::warn!("a Spoolman socket couldn't check its token: {e}"),
                }
            }
            _ = s.events.closed() => {
                let _ = ws
                    .send(Message::Close(Some(CloseFrame {
                        code: 1001,
                        reason: "Rollcall is shutting down.".into(),
                    })))
                    .await;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// At Debug, an error answer too large to read for its reason still
    /// goes out whole.
    #[tokio::test]
    async fn a_large_error_answer_goes_out_whole() {
        use tower::ServiceExt;
        let big = "x".repeat(100 * 1024);
        let sent = big.clone();
        // A fallback, not a route: the API document's test counts routes.
        let app = Router::new()
            .fallback(move || async move { (axum::http::StatusCode::BAD_REQUEST, sent) })
            .layer(middleware::from_fn(note));
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(std::io::sink)
            .finish();
        let _on = tracing::subscriber::set_default(subscriber);
        let req = Request::builder()
            .uri("/rc_x/api/v1/info")
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), axum::http::StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(body.len(), big.len());
    }

    #[test]
    fn the_log_never_shows_the_token() {
        assert_eq!(
            untokened("/rc_abc123/api/v1/spool/5"),
            "/***/api/v1/spool/5"
        );
        assert_eq!(untokened("/rc_abc123"), "/***");
        assert_eq!(untokened("/"), "/");
    }

    #[test]
    fn a_length_is_weighed_as_spoolman_does() {
        // Spoolman: 1000 mm of 1.75 mm filament at 1.24 g/cm³ is 2.98 g.
        let g = grams_of_length(dec!(1000), dec!(1.75), dec!(1.24)).unwrap();
        assert_eq!(g.round_dp(3), dec!(2.983));
        assert_eq!(
            grams_of_length(dec!(0), dec!(1.75), dec!(1.24)),
            Some(dec!(0))
        );
        // Too large to work out is None, not a panic.
        assert_eq!(grams_of_length(Decimal::MAX, dec!(1.75), dec!(1.24)), None);
    }

    #[test]
    fn card_uids_come_double_encoded_or_plain() {
        assert_eq!(
            card_uids(&json!("\"04a1b2c3,AA:BB:CC:DD\"")).unwrap(),
            ["04A1B2C3", "AABBCCDD"]
        );
        assert_eq!(
            card_uids(&json!("04A1B2C3, 04a1b2c3")).unwrap(),
            ["04A1B2C3"]
        );
        assert!(card_uids(&json!("\"\"")).unwrap().is_empty());
        assert!(card_uids(&Value::Null).unwrap().is_empty());
        assert!(card_uids(&json!("\"zz\"")).is_err());
        assert!(card_uids(&json!(12)).is_err());
    }

    #[test]
    fn the_list_takes_what_spoolman_clients_send() {
        assert_eq!(list_query(None).unwrap(), ListQuery::default());
        let q = list_query(Some(
            "limit=1000&offset=5&allow_archived=true&tag=04:a1&sort=filament.vendor.name:desc,id",
        ))
        .unwrap();
        assert_eq!(q.limit, Some(1000));
        assert_eq!(q.offset, 5);
        assert!(q.allow_archived);
        assert_eq!(q.tag.as_deref(), Some("04A1"));
        assert_eq!(
            q.sort,
            [
                (
                    vec!["filament".into(), "vendor".into(), "name".into()],
                    false
                ),
                (vec!["id".into()], true)
            ]
        );
        for bad in [
            "limit=x",
            "allow_archived=maybe",
            "tag=zz",
            "sort=nope",
            "sort=id:up",
            "location=Shelf",
        ] {
            assert!(list_query(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn sorting_puts_missing_values_last() {
        let mut v = vec![
            json!({"id": 1, "location": "b"}),
            json!({"id": 2}),
            json!({"id": 3, "location": "A"}),
        ];
        sort_spools(&mut v, &[(vec!["location".into()], true)]);
        let ids: Vec<i64> = v.iter().map(|x| x["id"].as_i64().unwrap()).collect();
        assert_eq!(ids, [3, 1, 2]);
    }

    #[test]
    fn colors_and_temperatures() {
        assert_eq!(hex("#ff00aa").as_deref(), Some("FF00AA"));
        assert_eq!(hex("nope"), None);
        assert_eq!(temp(Some(190), Some(230)), Some(json!(210)));
        assert_eq!(temp(None, Some(60)), Some(json!(60)));
        assert_eq!(temp(None, None), None);
    }
}
