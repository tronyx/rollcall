//! Slices from a Rollcall Connector: the slicer script on someone's network
//! hands them to the Rollcall Connector, which sends them here with its own
//! key and keeps them while Rollcall can't be reached.
//!
//! They wait on the Prints page of the one account an admin chose for that
//! Rollcall Connector, and take no filament by themselves. None is taken
//! until an admin has.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{self, Rights},
    db::now,
    error::{AppError, AppResult},
    events::{self, Change},
    gcode,
    models::{ConnectorSlice, User},
    ratelimit::{Limiter, bucket, too_many},
    repo::{accounts, connectors, prints},
    site::Caller,
};
use axum::{
    Extension,
    body::Body,
    extract::State,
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

/// The most of a slice's G-code lines: a real one's come to a few kilobytes.
pub const MAX_GCODE: usize = 64 * 1024;
/// The largest request: those lines as JSON, which can take two bytes for
/// one, and the rest.
const MAX_BODY: usize = 2 * MAX_GCODE + 8 * 1024;
/// How long ago a slice can have been made: a Rollcall Connector keeps none
/// longer.
const OLDEST: chrono::Duration = chrono::Duration::hours(24);
/// Slices one Rollcall Connector may send. A project's plates sliced all at
/// once each send one.
pub const A_MINUTE: u32 = 60;
pub const A_DAY: u32 = 1_000;

/// The code of a refusal that an admin can change, for the Rollcall
/// Connector to tell it from any other.
const OFF: &str = "slices_off";

#[derive(Clone)]
struct Limits {
    wrong_keys: Arc<Limiter<IpAddr>>,
    minute: Arc<Limiter<Uuid>>,
    day: Arc<Limiter<Uuid>>,
}

/// The address a Rollcall Connector sends slices to. It is outside the
/// sign-in: a Rollcall Connector's key is no account's.
pub fn public_routes() -> OpenApiRouter<AppState> {
    let limits = Limits {
        wrong_keys: Arc::new(Limiter::new(
            super::tunnel::WRONG_KEYS,
            super::tunnel::WRONG_KEYS_WINDOW,
        )),
        minute: Arc::new(Limiter::new(A_MINUTE, Duration::from_secs(60))),
        day: Arc::new(Limiter::new(A_DAY, Duration::from_secs(24 * 60 * 60))),
    };
    area(
        "Rollcall Connectors",
        OpenApiRouter::default().routes(routes!(slice).layer(Extension(limits))),
    )
}

/// The account the Rollcall Connector's slices are logged under, as long as
/// it may use one.
async fn owner(s: &AppState, chosen: Option<Uuid>) -> AppResult<User> {
    let off = |message: &str| AppError::Denied {
        code: OFF,
        message: message.into(),
    };
    let user = match chosen {
        Some(id) => accounts::find(&s.pool, id).await?,
        None => None,
    };
    let Some(user) = user else {
        return Err(off(
            "No account is chosen for this Rollcall Connector's slices. An admin chooses one in \
             Rollcall under Settings › Apps and printers.",
        ));
    };
    let rights = Rights {
        role: user.role,
        scope: None,
    };
    match super::connectors::check_may_use(s, &user, rights).await {
        Ok(()) => Ok(user),
        Err(AppError::Forbidden(_) | AppError::Denied { .. }) => Err(off(
            "The account chosen for this Rollcall Connector's slices may not use Rollcall \
             Connectors. An admin chooses another in Rollcall under Settings › Apps and printers.",
        )),
        Err(e) => Err(e),
    }
}

/// `POST /api/connector/slice`: a paired Rollcall Connector passes on a slice.
#[utoipa::path(
    post,
    path = "/connector/slice",
    summary = "Pass on a slice from the slicer script",
    description = "Called by the Rollcall Connector program, not by a person, with its key as \
                   `Authorization: Bearer rch_...`. The slice waits on the Prints page of the \
                   account an admin chose for the Rollcall Connector (`slices_owner_id`), as one \
                   from the slicer script does, and takes no filament by itself. A slice sent \
                   again with the same `id` within 48 hours is logged once, and one is passed \
                   over when a newer slice of the same name waits.",
    request_body = ConnectorSlice,
    responses(
        (status = 201, description = "It waits to be printed."),
        (status = 200, description = "Rollcall had it, or a newer slice of the same name waits."),
        (status = 400, description = "It can't be read, or uses no filament.", body = crate::openapi::ApiError),
        (status = 401, description = "No key, or not the key of a paired Rollcall Connector.", body = crate::openapi::ApiError),
        (status = 403, description = "`slices_off`: no account is chosen for this Rollcall Connector, or one that may not use Rollcall Connectors.", body = crate::openapi::ApiError),
        (status = 413, description = "More than 64 KB of G-code lines.", body = crate::openapi::ApiError),
        (status = 429, description = "More than 60 slices a minute or 1,000 a day, or too many wrong keys from this address. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
    security(("connector" = [])),
)]
async fn slice(
    State(s): State<AppState>,
    caller: Caller,
    Extension(limits): Extension<Limits>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Response> {
    // The key first: without one, nothing is read or said about anything
    // else. A right key is never held up by wrong ones from its address.
    let at = Instant::now();
    let key = auth::bearer_token(&headers).unwrap_or_default();
    let Some(connector) = auth::connector_key(&s.pool, key).await? else {
        return match limits.wrong_keys.take(bucket(caller.ip), at) {
            Ok(()) => Err(AppError::Unauthorized(super::tunnel::NO_KEY.into())),
            Err(wait) => Ok(too_many(wait, super::tunnel::TOO_MANY_KEYS)),
        };
    };
    for limit in [&limits.minute, &limits.day] {
        if let Err(wait) = limit.take(connector.id, at) {
            return Ok(too_many(
                wait,
                "Too many slices from this Rollcall Connector. Try again later.",
            ));
        }
    }
    let owner = owner(&s, connector.slices_owner_id).await?;

    let too_large = || AppError::TooLarge("A slice's G-code lines can be up to 64 KB.".to_string());
    let body = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| too_large())?;
    let slice: ConnectorSlice = serde_json::from_slice(&body)
        .map_err(|e| AppError::BadRequest(format!("That isn't a slice: {e}")))?;
    if slice.gcode.len() > MAX_GCODE {
        return Err(too_large());
    }
    let now = now();
    if connectors::has_slice(&s.pool, connector.id, slice.id, now).await? {
        return Ok(StatusCode::OK.into_response());
    }
    let sliced = gcode::parse(&slice.gcode);
    let name = super::prints::print_name(Some(&slice.name));
    let sliced_at = slice.sliced_at.clamp(now - OLDEST, now);
    let print = prints::create_late(&s.pool, owner.id, &name, &sliced, sliced_at).await?;
    // Kept last: a slice that couldn't be logged is taken when it is sent
    // again. One sent twice at the same moment is the same upload, which is
    // logged once too.
    connectors::took_slice(&s.pool, connector.id, slice.id, now).await?;
    if print.is_none() {
        return Ok(StatusCode::OK.into_response());
    }
    // Nobody signed in made this change, so the open pages hear of it here.
    let users = events::audience(&s.pool, owner.id)
        .await
        .unwrap_or_else(|_| vec![owner.id]);
    s.events.send(Change {
        topic: "prints".into(),
        client: None,
        users,
    });
    Ok(StatusCode::CREATED.into_response())
}
