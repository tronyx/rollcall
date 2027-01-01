//! The connector's own page: HTTPS on port 8443 with a certificate it makes
//! itself ([`cert`]), a password and sessions ([`auth`]), the page's own
//! API ([`api`]), and the built page's files ([`static_files`]).
//!
//! A connector that is an app on someone's own computer has the same page on
//! that computer only, with neither certificate nor password ([`local`]).

pub mod api;
pub mod auth;
pub mod cert;
pub mod local;
mod server;
pub mod slices;
pub mod static_files;

pub use api::Api;
pub use auth::Auth;
pub use local::Local;
pub use server::{listen, listen_local, serve, serve_local};
pub use slices::Taking;

use axum::{
    Json, Router,
    http::{HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::any,
};
use rustls::ServerConfig;
use std::{path::Path, sync::Arc, time::Duration};

/// The page's port when `CONNECTOR_PORT` doesn't say.
pub const DEFAULT_PORT: u16 = 8443;
/// How long requests under way have to finish once the connector is told to
/// stop.
pub const DRAIN: Duration = Duration::from_secs(5);
/// The largest request body: the API takes small JSON only.
const MAX_BODY: usize = 64 * 1024;

/// The page: its API behind [`auth::guard`], and the built page from `ui`
/// for every other path. Slices come in beside that, with a code of their
/// own ([`slices`]).
pub fn app(auth: Auth, api: Api, ui: &Path) -> Router {
    let taking = api.taking();
    let computers = taking.clone().map(slices::page_routes).unwrap_or_default();
    let open = taking.map(slices::open_routes).unwrap_or_default();
    let api = auth::routes()
        .merge(api::routes().with_state(api))
        .merge(computers.with_state(()))
        .route("/api/{*rest}", any(no_such_route))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(auth.clone(), auth::guard))
        .with_state(auth)
        .merge(open);
    api.fallback_service(static_files::router(ui))
        .layer(middleware::map_response(security_headers))
}

/// The page for this computer only: its API behind [`local::guard`], and
/// the page's files from `ui` for every other path. All of it answers to
/// the page's own address only.
pub fn local_app(local: Local, api: Api, ui: Router) -> Router {
    let api = local::routes()
        .merge(api::routes().with_state(api))
        .route("/api/{*rest}", any(no_such_route))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(local.clone(), local::guard))
        .with_state(local.clone());
    api.fallback_service(ui)
        .layer(middleware::from_fn_with_state(local, local::own_address))
        .layer(middleware::map_response(security_headers))
}

async fn no_such_route() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "not_found",
        "There's no such API route.",
    )
}

/// On every answer: never in a frame, no address sent on, no guessing
/// at what a file is.
async fn security_headers(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        );
    }
    res
}

/// An API error, as Rollcall's API writes one.
pub(crate) fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

/// The page's TLS, from the certificate in `dir` (made on the first
/// start). Its fingerprint is logged every time, so the customer can tell
/// the certificate their browser warns about is this connector's. It is
/// given too, for the settings files made on the page.
pub fn tls(dir: &Path) -> Result<(Arc<ServerConfig>, String), cert::CertError> {
    let (config, fingerprint) = cert::load_or_make(dir)?;
    tracing::info!("certificate fingerprint {fingerprint}");
    Ok((config, fingerprint))
}

/// Standard base64, with padding.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
