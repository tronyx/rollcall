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

mod auth;
mod routes;
mod shape;
mod socket;
mod write;

use crate::{
    AppState,
    ratelimit::{LOGIN_FAILURES, LOGIN_WINDOW, Limiter},
    site::Site,
};
use axum::{
    Extension, Router, middleware,
    routing::{delete, get, post, put},
};
use std::{net::IpAddr, sync::Arc};

use auth::{authorize, note, spoolman_response, unknown_path};
use routes::{
    add_field, fields, filament, filaments, health, info, list, one, read_only, setting, vendor,
    vendors,
};
use socket::socket;
use write::{link_tag, patch, unlink_tag, use_spool};

pub use write::{card_uids, grams_of_length};

/// Spoolman tokens start with this, so they're easy to tell from API tokens.
pub const TOKEN_PREFIX: &str = "rcsm_";

/// The Spoolman version `GET /info` gives. 0.27 brought native NFC tags,
/// which this API has: the U1 firmware's `tag_store: native` checks for it.
/// No client changes otherwise at 0.27 (the U1 firmware's default, the
/// `card_uids` field, stays as it was); Fluidd asks for the currency from
/// 0.16 on.
pub const VERSION: &str = "0.27.1";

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
