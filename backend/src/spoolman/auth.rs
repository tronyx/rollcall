//! The token: who a request is, the log line that never shows it, and the
//! shape of every answer.

use super::TOKEN_PREFIX;
use crate::{
    AppState,
    auth::hash_secret,
    error::AppError,
    logging::mask,
    models::User,
    ratelimit::{Limiter, client_ip, too_many},
    repo::spoolman::{self as store},
};
use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{net::IpAddr, sync::Arc, time::Instant};

pub(super) const UNKNOWN_TOKEN: &str = "This Spoolman address isn't valid: its token is unknown or was \
                             deleted. Make a new one in Rollcall under Settings › Apps and printers.";

/// The account a Spoolman token belongs to, and the token's hash, for the
/// handlers.
#[derive(Clone)]
pub(super) struct Caller {
    pub(super) user: User,
    pub(super) token_hash: Vec<u8>,
}

/// Middleware: lets a request through only with a Spoolman token in the
/// address, as the token's account. An unknown or deleted token is a 401,
/// the same either way. Only wrong tokens count against the address they
/// come from, and too many get a 429; a right token always goes through,
/// so a printer left with a deleted token doesn't lock out the printers
/// beside it.
pub(super) async fn authorize(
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
pub(super) fn untokened(path: &str) -> String {
    let rest = path.trim_start_matches('/');
    match rest.split_once('/') {
        Some((_, after)) => format!("/***/{after}"),
        None if rest.is_empty() => "/".into(),
        None => "/***".into(),
    }
}

/// Middleware: at Debug, says what each request asked and what it got,
/// with the reason for a refusal, and never the token.
pub(super) async fn note(req: Request, next: Next) -> Response {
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
pub(super) async fn spoolman_response(res: Response) -> Response {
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

pub(super) async fn unknown_path() -> AppError {
    AppError::NotFound("path")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, middleware};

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
}
