//! Rollcall Connectors: adding one with a pairing code, the list, renaming and
//! removing, and the one address a Rollcall Connector itself calls before it has
//! a key, to trade its pairing code for one.
//!
//! A Rollcall Connector's key signs nothing in. It is kept in the Rollcall
//! Connectors' own table, which neither the session, the API tokens nor the
//! Spoolman tokens are read from, so every address but the Rollcall Connector's
//! tunnel and the one it sends slices to ([`super::connector_slices`]) answers it like any unknown secret.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{self, Admin, CurrentUser, Rights},
    db::now,
    error::{AppError, AppResult},
    events::{self, Change},
    models::{
        Connector, NewConnector, PairConnector, PairedConnector, PairingCode, RemovedConnector,
        Role, UpdateConnector, User,
    },
    ratelimit::{Limiter, bucket, too_many},
    repo::{accounts, connections, connectors},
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

/// What a member is told while only admins may use a Rollcall Connector.
pub(crate) const ADMINS_ONLY: &str = "Only an admin can connect printers through a Rollcall \
                                      Connector while local network addresses are off for \
                                      everyone else.";

/// Wrong pairing codes, counted for each address.
#[derive(Clone)]
struct PairingLimit(Arc<Limiter<IpAddr>>);

/// The address a Rollcall Connector calls with no sign-in at all: it has only
/// its pairing code. Each router gets its own counts.
pub fn public_routes() -> OpenApiRouter<AppState> {
    let limit = PairingLimit(Arc::new(Limiter::new(PAIRING_FAILURES, PAIRING_WINDOW)));
    area(
        "Rollcall Connectors",
        OpenApiRouter::default().routes(routes!(pair).layer(Extension(limit))),
    )
}

/// Routes for a signed-in account.
pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Rollcall Connectors",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(rename, remove)),
    )
}

/// Who may use a Rollcall Connector, and so who is shown them: an admin always.
/// On a hosted Rollcall, a member too. Elsewhere a Rollcall Connector reaches
/// local network addresses, so a member may only while an admin has those on for
/// everyone, the rule [`super::check_target`] has for a printer's address. A
/// view-only account never.
pub(crate) async fn check_may_use(s: &AppState, me: &User, rights: Rights) -> AppResult<()> {
    if rights.view_only() {
        return Err(AppError::Forbidden(
            "A view-only account can't connect printers, so it isn't shown the Rollcall Connectors.".into(),
        ));
    }
    if me.is_admin || crate::net::hosted() || accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    // An admin's own token that isn't allowed this far acts as a member.
    if rights.role == Role::Admin {
        return Err(AppError::Denied {
            code: "token_scope",
            message:
                "This token can't manage Rollcall Connectors. Use a full-access token or sign in."
                    .into(),
        });
    }
    Err(AppError::Forbidden(ADMINS_ONLY.into()))
}

/// Tells the open pages of every account that is shown the Rollcall Connectors
/// that they changed. Rollcall Connectors belong to the whole Rollcall, so this
/// goes past the accounts [`events::announce`] tells for the one that made a
/// change. `client` is the tab that made it, which skips it.
pub(super) async fn tell(s: &AppState, client: Option<String>) {
    let Ok(users) = accounts::list_users(&s.pool).await else {
        return;
    };
    s.events.send(Change {
        topic: "connectors".into(),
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

/// `connector` as `me` sees it: with whether it is connected right now, and
/// whose slices it sends only for an admin or that account.
fn shown(s: &AppState, me: &User, mut connector: Connector) -> Connector {
    connector.connected = s.connectors.connected(connector.id);
    connector.slices_owner_id = connector
        .slices_owner_id
        .filter(|owner| me.is_admin || *owner == me.id);
    connector
}

#[utoipa::path(
    get,
    path = "/connectors",
    summary = "The Rollcall Connectors",
    description = "A Rollcall Connector is a small program on your own network that connects \
                   out to Rollcall, so Rollcall can reach the printers there through it. \
                   Rollcall Connectors belong to the whole Rollcall, not to one account. This \
                   lists every Rollcall Connector, the ones still waiting for their pairing \
                   code too (`paired` is false; they are left out once the code has run out). A \
                   Rollcall Connector's key is never sent back. For the accounts that may \
                   connect a printer through a Rollcall Connector: admins; members too on a \
                   hosted Rollcall, and elsewhere while an admin has local network addresses on \
                   for everyone.",
    responses(
        (status = 200, body = [Connector]),
        (status = 403, description = "A view-only account, a member while only admins may use a Rollcall Connector, or then an admin's API token without full access.", body = crate::openapi::ApiError),
    ),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
) -> AppResult<Json<Vec<Connector>>> {
    check_may_use(&s, &me, rights).await?;
    let all = connectors::listed(&s.pool, now()).await?;
    Ok(Json(all.into_iter().map(|h| shown(&s, &me, h)).collect()))
}

#[utoipa::path(
    post,
    path = "/connectors",
    summary = "Add a Rollcall Connector",
    description = "Makes a Rollcall Connector that waits to be paired, and the pairing code to \
                   enter in the Rollcall Connector program. The code works once, for 10 \
                   minutes; it is shown this once, and only its SHA-256 is kept. A Rollcall \
                   Connector whose code ran out unused is dropped.",
    responses(
        (status = 201, description = "The Rollcall Connector's id and its pairing code.", body = PairingCode),
        (status = 400, description = "No name, or one of more than 200 characters.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn create(
    State(s): State<AppState>,
    Admin(me): Admin,
    headers: HeaderMap,
    Json(body): Json<NewConnector>,
) -> AppResult<(StatusCode, Json<PairingCode>)> {
    let at = now();
    connectors::sweep_unpaired(&s.pool, at).await?;
    let code = auth::new_setup_code();
    let hash = auth::pairing_code_hash(&code).expect("a new code is a code");
    let expires_at = at + chrono::Duration::minutes(PAIRING_MINUTES);
    let id =
        connectors::create_pending(&s.pool, &body.name, Some(me.id), &hash, expires_at).await?;
    tracing::info!(connector = %id, by = %me.id, "a Rollcall Connector was added, and waits for its pairing code");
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
    path = "/connectors/{id}",
    summary = "Rename a Rollcall Connector, or choose whose slices it sends",
    description = "What is left out stays. With a `slices_owner_id`, the slices the slicer \
                   script hands to this Rollcall Connector wait on that account's Prints page; \
                   with `null`, as it starts, Rollcall takes none from it.",
    responses(
        (status = 200, body = Connector),
        (status = 400, description = "No name, one of more than 200 characters, or an account that doesn't exist or is view-only.", body = crate::openapi::ApiError),
        (status = 404, description = "No such Rollcall Connector.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn rename(
    State(s): State<AppState>,
    Admin(me): Admin,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateConnector>,
) -> AppResult<Json<Connector>> {
    // All of it is checked before any of it is kept.
    connectors::get(&s.pool, id).await?;
    if let Some(Some(owner)) = body.slices_owner_id {
        match accounts::find(&s.pool, owner).await? {
            Some(user) if user.role != Role::Viewer => {}
            Some(_) => {
                return Err(AppError::BadRequest(
                    "A view-only account can't have slices logged under it.".into(),
                ));
            }
            None => return Err(AppError::BadRequest("There's no such account.".into())),
        }
    }
    if let Some(name) = &body.name {
        connectors::rename(&s.pool, id, name).await?;
    }
    if let Some(owner) = body.slices_owner_id {
        connectors::set_slices_owner(&s.pool, id, owner).await?;
        tracing::info!(connector = %id, by = %me.id, on = owner.is_some(), "whose slices a Rollcall Connector sends was changed");
    }
    let connector = connectors::get(&s.pool, id).await?;
    // The name a connected connector is listed under.
    s.connectors.renamed(id, &connector.name);
    tell(&s, events::client_id(&headers)).await;
    Ok(Json(shown(&s, &me, connector)))
}

#[utoipa::path(
    delete,
    path = "/connectors/{id}",
    summary = "Remove a Rollcall Connector",
    description = "The Rollcall Connector's key stops working and its connection to Rollcall is \
                   closed at once. Every printer connection that went through it is turned off \
                   and left without a Rollcall Connector (`disabled` names the printers): none \
                   goes on to reach its printer another way until someone chooses one. Rollcall \
                   keeps that each lost its Rollcall Connector (`connector_removed` on the \
                   connection), and turns none of them on again until a save names another \
                   Rollcall Connector or says `direct: true`.",
    responses(
        (status = 200, body = RemovedConnector),
        (status = 404, description = "No such Rollcall Connector.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn remove(
    State(s): State<AppState>,
    Admin(me): Admin,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> AppResult<Json<RemovedConnector>> {
    let disabled = connectors::remove(&s.pool, id).await?;
    // Its key is gone from the database, so it can't connect again: now
    // the tunnel it has open goes too.
    s.connectors.close(id);
    for printer in &disabled {
        s.printers.reload(*printer).await;
    }
    tracing::info!(
        connector = %id,
        by = %me.id,
        printers = disabled.len(),
        "a Rollcall Connector was removed"
    );
    tell(&s, events::client_id(&headers)).await;
    tell_owners(&s, &disabled).await;
    Ok(Json(RemovedConnector { disabled }))
}

/// `POST /api/connector/pair`: a Rollcall Connector trades the pairing code
/// typed into it for its own key. Nobody is signed in here: the code is all the
/// Rollcall Connector has.
#[utoipa::path(
    post,
    path = "/connector/pair",
    summary = "Trade a pairing code for a Rollcall Connector's key",
    description = "Called by the Rollcall Connector program, not by a person: it needs no \
                   sign-in, only the pairing code an admin was shown when adding the Rollcall \
                   Connector. The answer has the Rollcall Connector's key, this once; Rollcall \
                   keeps only its SHA-256. The key is good for the Rollcall Connector's own \
                   connection to Rollcall, for sending slices once an admin has chosen an \
                   account for them, and for nothing else: it is no API token, and every other \
                   address answers it `401`. A code works once. A wrong code, a used one \
                   and one that has run out get the same `401`. After 5 of those in 10 minutes \
                   an address must wait, whatever code it sends then.",
    responses(
        (status = 200, description = "The Rollcall Connector's key.", body = PairedConnector),
        (status = 401, description = "The code is wrong, was used, or has run out.", body = crate::openapi::ApiError),
        (status = 429, description = "Too many wrong codes from this address. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
)]
async fn pair(
    State(s): State<AppState>,
    caller: Caller,
    Extension(PairingLimit(limit)): Extension<PairingLimit>,
    Json(body): Json<PairConnector>,
) -> AppResult<Response> {
    let ip = bucket(caller.ip);
    // Counted before the code is looked at, and given back when it was
    // right: an address that is over its limit gets nowhere with a right
    // guess either, and tries sent all at once are each counted.
    if let Err(wait) = limit.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many wrong pairing codes for a Rollcall Connector");
        return Ok(too_many(
            wait,
            "Too many wrong pairing codes. Try again later.",
        ));
    }
    let key = auth::new_connector_key();
    let at = now();
    let paired = match auth::pairing_code_hash(&body.code) {
        Some(code) => connectors::redeem(&s.pool, &code, at, &auth::hash_secret(&key)).await?,
        None => None,
    };
    let Some(id) = paired else {
        tracing::warn!(%ip, "a pairing code for a Rollcall Connector that is wrong, was used or has run out");
        return Err(AppError::Unauthorized(NO_PAIRING.into()));
    };
    limit.refund(&ip);
    // The connector has its key from here on, so this can't be what fails it.
    if let Err(e) = connectors::met(&s.pool, id, &body.platform, &body.version, at).await {
        tracing::warn!(connector = %id, "what a Rollcall Connector said it is wasn't kept: {e}");
    }
    tracing::info!(connector = %id, %ip, "a Rollcall Connector traded its pairing code for its key");
    // Nobody signed in made this change, so the open pages hear of it here.
    tell(&s, None).await;
    Ok(Json(PairedConnector {
        key,
        connector_id: id,
    })
    .into_response())
}
