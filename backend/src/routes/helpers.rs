//! Helpers: adding one with a pairing code, the list, renaming and
//! removing, and the one address a helper itself calls before it has a
//! key, to trade its pairing code for one.
//!
//! A helper's key signs nothing in. It is kept in the helpers' own table,
//! which neither the session, the API tokens nor the Spoolman tokens are
//! read from, so every address but the helper's tunnel answers it like
//! any unknown secret.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{self, Admin, CurrentUser, Rights},
    db::now,
    error::{AppError, AppResult},
    events::{self, Change},
    models::{
        Helper, NewHelper, PairHelper, PairedHelper, PairingCode, RemovedHelper, RenameHelper,
        Role, User,
    },
    ratelimit::{Limiter, bucket, too_many},
    repo::{accounts, connections, helpers},
    site::Caller,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use std::{
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

/// How long a pairing code works.
const PAIRING_MINUTES: i64 = 10;
/// Wrong pairing codes an address gets in `PAIRING_WINDOW`.
pub const PAIRING_FAILURES: u32 = 5;
pub const PAIRING_WINDOW: Duration = Duration::from_secs(10 * 60);

/// What a pairing that fails says. A wrong code, one that was used and one
/// that has run out all get it, so the answer tells nothing about a code.
const NO_PAIRING: &str = "That pairing code isn't right, or it has run out. Make a new one in \
                          Rollcall under Settings › Apps and printers.";

/// What a member is told while only admins may use a helper.
pub(crate) const ADMINS_ONLY: &str = "Only an admin can connect printers through a helper while \
                                      local network addresses are off for everyone else.";

/// Wrong pairing codes, counted for each address.
#[derive(Clone)]
struct PairingLimit(Arc<Limiter<IpAddr>>);

/// The address a helper calls with no sign-in at all: it has only its
/// pairing code. Each router gets its own counts.
pub fn public_routes() -> OpenApiRouter<AppState> {
    let limit = PairingLimit(Arc::new(Limiter::new(PAIRING_FAILURES, PAIRING_WINDOW)));
    area(
        "Helpers",
        OpenApiRouter::default().routes(routes!(pair).layer(Extension(limit))),
    )
}

/// Routes for a signed-in account.
pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Helpers",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(rename, remove)),
    )
}

/// Who may use a helper, and so who is shown them: an admin always. On a
/// hosted Rollcall, a member too. Elsewhere a helper reaches local network
/// addresses, so a member may only while an admin has those on for
/// everyone, the rule [`super::check_target`] has for a printer's address.
/// A view-only account never.
pub(crate) async fn check_may_use(s: &AppState, me: &User, rights: Rights) -> AppResult<()> {
    if rights.view_only() {
        return Err(AppError::Forbidden(
            "A view-only account can't connect printers, so it isn't shown the helpers.".into(),
        ));
    }
    if me.is_admin || crate::net::hosted() || accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    // An admin's own token that isn't allowed this far acts as a member.
    if rights.role == Role::Admin {
        return Err(AppError::Denied {
            code: "token_scope",
            message: "This token can't manage helpers. Use a full-access token or sign in.".into(),
        });
    }
    Err(AppError::Forbidden(ADMINS_ONLY.into()))
}

/// Tells the open pages of every account that is shown the helpers that
/// they changed. Helpers belong to the whole Rollcall, so this goes past
/// the accounts [`events::announce`] tells for the one that made a change.
/// `client` is the tab that made it, which skips it.
pub(super) async fn tell(s: &AppState, client: Option<String>) {
    let Ok(users) = accounts::list_users(&s.pool).await else {
        return;
    };
    s.events.send(Change {
        topic: "helpers".into(),
        client,
        users: users
            .into_iter()
            .filter(|u| u.role != Role::Viewer)
            .map(|u| u.id)
            .collect(),
    });
}

/// Tells the owners of `printers` (and whoever sees their printers) that
/// their printers changed: a connection was turned off under them.
async fn tell_owners(s: &AppState, printers: &[Uuid]) {
    let mut users = Vec::new();
    for printer in printers {
        if let Ok(Some(c)) = connections::get(&s.pool, *printer).await {
            let seen_by = events::audience(&s.pool, c.owner_id).await;
            users.extend(seen_by.unwrap_or_else(|_| vec![c.owner_id]));
        }
    }
    users.sort();
    users.dedup();
    if !users.is_empty() {
        s.events.send(Change {
            topic: "printers".into(),
            client: None,
            users,
        });
    }
}

/// `helper` with whether it is connected right now.
fn shown(s: &AppState, mut helper: Helper) -> Helper {
    helper.connected = s.helpers.connected(helper.id);
    helper
}

#[utoipa::path(
    get,
    path = "/helpers",
    summary = "The helpers",
    description = "A helper is a small program on your own network that connects out to \
                   Rollcall, so Rollcall can reach the printers there through it. Helpers belong \
                   to the whole Rollcall, not to one account. This lists every helper, the ones \
                   still waiting for their pairing code too (`paired` is false; they are left out \
                   once the code has run out). A helper's key is never sent back. For the accounts that \
                   may connect a printer through a helper: admins; members too on a hosted \
                   Rollcall, and elsewhere while an admin has local network addresses on for \
                   everyone.",
    responses(
        (status = 200, body = [Helper]),
        (status = 403, description = "A view-only account, a member while only admins may use a helper, or then an admin's API token without full access.", body = crate::openapi::ApiError),
    ),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
) -> AppResult<Json<Vec<Helper>>> {
    check_may_use(&s, &me, rights).await?;
    let all = helpers::listed(&s.pool, now()).await?;
    Ok(Json(all.into_iter().map(|h| shown(&s, h)).collect()))
}

#[utoipa::path(
    post,
    path = "/helpers",
    summary = "Add a helper",
    description = "Makes a helper that waits to be paired, and the pairing code to enter in \
                   the helper program. The code works once, for 10 minutes; it is shown this \
                   once, and only its SHA-256 is kept. A helper whose code ran out unused is \
                   dropped.",
    responses(
        (status = 201, description = "The helper's id and its pairing code.", body = PairingCode),
        (status = 400, description = "No name, or one of more than 200 characters.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn create(
    State(s): State<AppState>,
    Admin(me): Admin,
    headers: HeaderMap,
    Json(body): Json<NewHelper>,
) -> AppResult<(StatusCode, Json<PairingCode>)> {
    let at = now();
    helpers::sweep_unpaired(&s.pool, at).await?;
    let code = auth::new_setup_code();
    let hash = auth::pairing_code_hash(&code).expect("a new code is a code");
    let expires_at = at + chrono::Duration::minutes(PAIRING_MINUTES);
    let id = helpers::create_pending(&s.pool, &body.name, Some(me.id), &hash, expires_at).await?;
    tracing::info!(helper = %id, by = %me.id, "a helper was added, and waits for its pairing code");
    tell(&s, events::client_id(&headers)).await;
    Ok((
        StatusCode::CREATED,
        Json(PairingCode {
            id,
            code,
            expires_at,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/helpers/{id}",
    summary = "Rename a helper",
    responses(
        (status = 200, body = Helper),
        (status = 400, description = "No name, or one of more than 200 characters.", body = crate::openapi::ApiError),
        (status = 404, description = "No such helper.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn rename(
    State(s): State<AppState>,
    _: Admin,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<RenameHelper>,
) -> AppResult<Json<Helper>> {
    helpers::rename(&s.pool, id, &body.name).await?;
    let helper = helpers::get(&s.pool, id).await?;
    // The name a connected helper is listed under.
    s.helpers.renamed(id, &helper.name);
    tell(&s, events::client_id(&headers)).await;
    Ok(Json(shown(&s, helper)))
}

#[utoipa::path(
    delete,
    path = "/helpers/{id}",
    summary = "Remove a helper",
    description = "The helper's key stops working and its connection to Rollcall is closed at \
                   once. Every printer connection that went through it is turned off and left \
                   without a helper (`disabled` names the printers): none goes on to reach its \
                   printer another way until someone chooses one. Rollcall keeps that each \
                   lost its helper (`helper_removed` on the connection), and turns none of \
                   them on again until a save names another helper or says `direct: true`.",
    responses(
        (status = 200, body = RemovedHelper),
        (status = 404, description = "No such helper.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn remove(
    State(s): State<AppState>,
    Admin(me): Admin,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<RemovedHelper>> {
    let disabled = helpers::remove(&s.pool, id).await?;
    // Its key is gone from the database, so it can't connect again: now
    // the tunnel it has open goes too.
    s.helpers.close(id);
    for printer in &disabled {
        s.printers.reload(*printer).await;
    }
    tracing::info!(
        helper = %id,
        by = %me.id,
        printers = disabled.len(),
        "a helper was removed"
    );
    tell(&s, events::client_id(&headers)).await;
    tell_owners(&s, &disabled).await;
    Ok(Json(RemovedHelper { disabled }))
}

/// `POST /api/helper/pair`: a helper trades the pairing code typed into it
/// for its own key. Nobody is signed in here: the code is all the helper
/// has.
#[utoipa::path(
    post,
    path = "/helper/pair",
    summary = "Trade a pairing code for a helper's key",
    description = "Called by the helper program, not by a person: it needs no sign-in, only \
                   the pairing code an admin was shown when adding the helper. The answer has \
                   the helper's key, this once; Rollcall keeps only its SHA-256. The key is good \
                   for the helper's own connection to Rollcall and for nothing else: it is no \
                   API token, and every other address answers it `401`. A code works once. A \
                   wrong code, a used one and one that has run out get the same `401`. After 5 \
                   of those in 10 minutes an address must wait, whatever code it sends then.",
    responses(
        (status = 200, description = "The helper's key.", body = PairedHelper),
        (status = 401, description = "The code is wrong, was used, or has run out.", body = crate::openapi::ApiError),
        (status = 429, description = "Too many wrong codes from this address. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
)]
async fn pair(
    State(s): State<AppState>,
    caller: Caller,
    Extension(PairingLimit(limit)): Extension<PairingLimit>,
    Json(body): Json<PairHelper>,
) -> AppResult<Response> {
    let ip = bucket(caller.ip);
    // Counted before the code is looked at, and given back when it was
    // right: an address that is over its limit gets nowhere with a right
    // guess either, and tries sent all at once are each counted.
    if let Err(wait) = limit.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many wrong pairing codes for a helper");
        return Ok(too_many(
            wait,
            "Too many wrong pairing codes. Try again later.",
        ));
    }
    let key = auth::new_helper_key();
    let at = now();
    let paired = match auth::pairing_code_hash(&body.code) {
        Some(code) => helpers::redeem(&s.pool, &code, at, &auth::hash_secret(&key)).await?,
        None => None,
    };
    let Some(id) = paired else {
        tracing::warn!(%ip, "a pairing code for a helper that is wrong, was used or has run out");
        return Err(AppError::Unauthorized(NO_PAIRING.into()));
    };
    limit.refund(&ip);
    // The helper has its key from here on, so this can't be what fails it.
    if let Err(e) = helpers::met(&s.pool, id, &body.platform, &body.version, at).await {
        tracing::warn!(helper = %id, "what a helper said it is wasn't kept: {e}");
    }
    tracing::info!(helper = %id, %ip, "a helper traded its pairing code for its key");
    // Nobody signed in made this change, so the open pages hear of it here.
    tell(&s, None).await;
    Ok(Json(PairedHelper { key, helper_id: id }).into_response())
}
