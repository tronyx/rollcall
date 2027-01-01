use crate::openapi::area;
use crate::web::WebApp;
use crate::{AppState, config::Config, error::error_response, site::Site};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::json;
use std::{any::Any, sync::Arc};
use tower::ServiceExt;
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    cors::{Any as AnyOrigin, CorsLayer},
    trace::TraceLayer,
};
use utoipa_axum::{router::OpenApiRouter, routes};

mod activity;
mod ai;
mod auth;
mod backups;
mod barcodes;
mod catalog;
mod connections;
mod connector_slices;
mod connectors;
mod custom;
mod discovery;
mod dryers;
mod drying;
mod equipment;
mod filaments;
mod humidity;
mod jobs;
mod labels;
mod library;
mod logging;
mod lookups;
mod maintenance;
mod notifications;
mod orders;
mod paged;
mod photos;
mod prints;
mod products;
mod projects;
mod queue;
mod quote_links;
mod rates;
mod reorder;
mod retention;
mod settings;
mod spools;
mod stats;
mod tuned;
mod tunnel;
mod update;

/// Refuses a `target` (a printer address or channel URL) a non-admin may
/// not use: one on the machine Rollcall runs on or a link-local address,
/// always, and any local network address while an admin has turned those
/// off. On a hosted Rollcall, any address that isn't public, for an admin
/// too.
pub(crate) async fn check_target(
    s: &AppState,
    me: &crate::models::User,
    target: Option<&str>,
) -> crate::error::AppResult<()> {
    use crate::net::Reach;
    let Some(target) = target.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(());
    };
    if crate::net::hosted() {
        return if Reach::Public.refuses_target(target).await {
            Err(crate::error::AppError::Forbidden(
                crate::net::HOSTED_ONLY.into(),
            ))
        } else {
            Ok(())
        };
    }
    if me.is_admin {
        return Ok(());
    }
    if Reach::Network.refuses_target(target).await {
        return Err(crate::error::AppError::Forbidden(
            "Only an admin can use an address on the machine Rollcall runs on (like \
             localhost or 127.0.0.1) or a link-local address. Use the device's address on \
             your network, or ask an admin."
                .into(),
        ));
    }
    if crate::repo::accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    if Reach::Public.refuses_target(target).await {
        return Err(crate::error::AppError::Forbidden(
            "Local network addresses are off for non-admins. An admin can turn them on in \
             Settings › Accounts, or use a public address."
                .into(),
        ));
    }
    Ok(())
}

/// API routes only, for integration tests: served at no particular address
/// and trusting no proxy. Everything but health, the time, signing in and
/// the public library pages needs a session cookie or an API token.
pub fn api(state: AppState) -> Router {
    api_at(state, Site::default())
}

/// The Spoolman-compatible API only (see [`crate::spoolman`]), for
/// integration tests: what `router` serves under `/spoolman`.
pub fn spoolman(state: AppState) -> Router {
    crate::spoolman::router(state, Site::default())
}

/// Every route under `/api`, each registered together with its description
/// (see `openapi`): the ones anyone can call, and the ones for a signed-in
/// account. This is all of them, so the document can't miss one.
pub(crate) fn described() -> (OpenApiRouter<AppState>, OpenApiRouter<AppState>) {
    let public = OpenApiRouter::default()
        .merge(area(
            "Status",
            OpenApiRouter::default()
                .routes(routes!(health))
                .routes(routes!(time)),
        ))
        .merge(auth::public_routes())
        .merge(connectors::public_routes())
        .merge(tunnel::public_routes())
        .merge(connector_slices::public_routes())
        .merge(library::public_routes())
        .merge(quote_links::public_routes());
    let protected = OpenApiRouter::default()
        .merge(auth::routes())
        .merge(activity::routes())
        .merge(ai::routes())
        .merge(backups::routes())
        .merge(logging::routes())
        .merge(retention::routes())
        .merge(rates::routes())
        .merge(spools::routes())
        .merge(custom::routes())
        .merge(filaments::routes())
        .merge(barcodes::routes())
        .merge(lookups::routes())
        .merge(notifications::routes())
        .merge(stats::routes())
        .merge(settings::routes())
        .merge(connections::routes())
        .merge(discovery::routes())
        .merge(connectors::routes())
        .merge(tuned::routes())
        .merge(update::routes())
        .merge(humidity::routes())
        .merge(jobs::routes())
        .merge(dryers::routes())
        .merge(drying::routes())
        .merge(reorder::routes())
        .merge(equipment::routes())
        .merge(maintenance::routes())
        .merge(photos::routes())
        .merge(prints::routes())
        .merge(orders::routes())
        .merge(products::routes())
        .merge(projects::routes())
        .merge(queue::routes())
        .merge(labels::routes())
        .merge(library::routes())
        .merge(catalog::routes())
        .merge(crate::mcp::routes())
        .merge(crate::events::routes())
        .merge(area(
            "Status",
            OpenApiRouter::default().routes(routes!(openapi_json)),
        ));
    (public, protected)
}

/// The API as it is served at `site`.
pub fn api_at(state: AppState, site: Site) -> Router {
    let (public, protected) = described();
    let protected = Router::from(protected)
        // Layers added later run first, so `announce` sees the signed-in user.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::events::announce,
        ))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::auth::require_user,
        ));
    Router::from(public)
        .merge(protected)
        .fallback(unknown_path)
        // Layers added later run first: `site` is there for everything, and
        // a refusal gets the same headers as any other answer.
        .layer(middleware::from_fn(crate::site::own_pages_only))
        .layer(middleware::map_response(api_response))
        .layer(Extension(Arc::new(site)))
        // Outermost, so every answer is counted, refusals too.
        .layer(middleware::from_fn(crate::metrics::track))
        .with_state(state)
}

/// `GET /api/openapi.json`: the description of this API, for any OpenAPI
/// viewer or code generator.
#[utoipa::path(
    get,
    path = "/openapi.json",
    summary = "This description of the API",
    responses((status = 200, description = "An OpenAPI 3.1 document.", body = Object)),
)]
async fn openapi_json() -> Json<&'static serde_json::Value> {
    Json(crate::openapi::document())
}

/// What `GET /api/health` answers.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct Health {
    /// `ok` or `unavailable`.
    status: String,
    /// Only when the database isn't answering.
    #[schema(nullable = false)]
    error: Option<crate::openapi::ApiErrorDetail>,
}

/// What `GET /api/time` answers.
#[derive(serde::Serialize, utoipa::ToSchema)]
struct ServerTime {
    /// The server's clock, in UTC to the millisecond, like
    /// `2026-12-24T20:49:37.649Z`.
    now: String,
}

/// `GET /api/time`: the server's clock, so a page can count down to a
/// time the server set (a dry's end) even on a device whose own clock is
/// off. Only the time, so no sign-in is needed; no database either.
#[utoipa::path(
    get,
    path = "/time",
    summary = "The server's clock",
    responses((status = 200, description = "The time now.", body = ServerTime)),
)]
async fn time() -> Json<ServerTime> {
    Json(ServerTime {
        now: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })
}

/// How long the database gets to answer a health check. Docker's waits
/// five seconds for `rollcall health` in all.
const HEALTH_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// `GET /api/health`: `{"status":"ok"}` while Rollcall can reach its
/// database, and a 503 when the database doesn't answer in time, so a
/// container whose database is gone shows as unhealthy.
#[utoipa::path(
    get,
    path = "/health",
    summary = "Whether Rollcall is up and can reach its database",
    responses(
        (status = 200, description = "Up.", body = Health),
        (status = 503, description = "The database isn't answering.", body = Health),
    ),
)]
async fn health(axum::extract::State(s): axum::extract::State<AppState>) -> Response {
    let asked = tokio::time::timeout(HEALTH_WAIT, crate::repo::ping(&s.pool)).await;
    let problem = match asked {
        Ok(Ok(())) => return Json(json!({ "status": "ok" })).into_response(),
        Ok(Err(e)) => e.to_string(),
        Err(_) => format!("no answer in {} s", HEALTH_WAIT.as_secs()),
    };
    tracing::warn!("health check: the database isn't answering: {problem}");
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({
            "status": "unavailable",
            "error": { "code": "unavailable", "message": "The database isn't answering." },
        })),
    )
        .into_response()
}

/// The header a request's id travels in.
pub const REQUEST_ID: &str = "x-request-id";

/// A request's id, for its log lines.
#[derive(Clone)]
struct RequestId(String);

/// An id a proxy sent is kept when it's short and plain, so one request
/// has one id all the way through. Anything else gets a new one.
fn sent_request_id(headers: &HeaderMap) -> Option<String> {
    let id = headers.get(REQUEST_ID)?.to_str().ok()?;
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    ok.then(|| id.to_string())
}

/// Gives every request an id: it's in the request's log lines and on the
/// response as `X-Request-Id`, so a report of a failed request can be
/// matched to what the log says about it.
async fn request_id(mut req: Request, next: middleware::Next) -> Response {
    let id =
        sent_request_id(req.headers()).unwrap_or_else(|| uuid::Uuid::now_v7().simple().to_string());
    req.extensions_mut().insert(RequestId(id.clone()));
    let mut res = next.run(req).await;
    if let Ok(value) = HeaderValue::from_str(&id) {
        res.headers_mut().insert(REQUEST_ID, value);
    }
    res
}

/// The span a request's log lines are in. Its id and method always; the
/// address only with debug logging, as tower-http's own span has it,
/// because some addresses carry a short-lived token.
fn request_span(req: &Request) -> tracing::Span {
    let id = req
        .extensions()
        .get::<RequestId>()
        .map_or("", |id| id.0.as_str());
    let span = tracing::info_span!(
        "request",
        id,
        method = %req.method(),
        uri = tracing::field::Empty,
    );
    if tracing::enabled!(target: "tower_http::trace", tracing::Level::DEBUG) {
        span.record("uri", tracing::field::display(logged_uri(req.uri())));
    }
    span
}

/// An address as it goes in the log, without what signs someone in: the Spoolman
/// token in `/spoolman/<token>/` (which lasts until it's deleted), the token in
/// a slicer's `/open/<token>/` link, and the values of `code`, `state` and
/// `token` in the query, such as Etsy's sign-in code. A Rollcall Connector's key
/// belongs in no address; one that is put there all the same is hidden wherever
/// it is.
pub(crate) fn logged_uri(uri: &Uri) -> String {
    // The prefix with enough of a key after it to be one, or most of one.
    let connector_key = |text: &str| {
        let prefix = crate::auth::CONNECTOR_KEY_PREFIX;
        text.match_indices(prefix).any(|(at, _)| {
            let after = &text.as_bytes()[at + prefix.len()..];
            after.iter().take_while(|b| b.is_ascii_hexdigit()).count() >= 16
        })
    };
    let mut path = String::new();
    let mut hide_next = false;
    for (i, part) in uri.path().split('/').enumerate() {
        if i > 0 {
            path.push('/');
        }
        if (hide_next && !part.is_empty()) || connector_key(part) {
            path.push('…');
        } else {
            path.push_str(part);
        }
        hide_next = matches!(part, "spoolman" | "open");
    }
    let Some(query) = uri.query() else {
        return path;
    };
    let query: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((key, _)) if matches!(key, "code" | "state" | "token") => format!("{key}=…"),
            Some((key, value)) if connector_key(value) && !connector_key(key) => format!("{key}=…"),
            _ if connector_key(pair) => "…".to_string(),
            _ => pair.to_string(),
        })
        .collect();
    format!("{path}?{}", query.join("&"))
}

/// `/api/...` paths that don't exist get the API's 404, not the web app.
async fn unknown_path() -> Response {
    error_response(
        StatusCode::NOT_FOUND,
        "not_found",
        "There is nothing at this address.",
    )
}

/// Every API answer: errors in the one JSON shape, and nothing kept by
/// browsers or proxies unless the handler asked for it (photos and model
/// files do).
async fn api_response(res: Response) -> Response {
    let json = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let failed = res.status().is_client_error() || res.status().is_server_error();
    let mut res = if failed && !json {
        plain_error(res).await
    } else {
        res
    };
    res.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    res
}

/// What axum says when it turns a request away before a handler sees it,
/// with the status it chose, as the API's JSON error. Its own text names
/// Rust types and repeats what was sent, so only what it says about a JSON
/// body, which is the caller's to fix, is passed on.
async fn plain_error(res: Response) -> Response {
    let (mut parts, body) = res.into_parts();
    let text = axum::body::to_bytes(body, 2048)
        .await
        .ok()
        .and_then(|b| String::from_utf8(b.to_vec()).ok())
        .unwrap_or_default();
    let (code, message) = match parts.status {
        StatusCode::BAD_REQUEST if text.starts_with("Invalid URL") => (
            "bad_request",
            "That address isn't valid: an id in it is malformed.".to_string(),
        ),
        StatusCode::BAD_REQUEST if text.starts_with("Failed to deserialize query string") => (
            "bad_request",
            "A value after the ? in that address isn't valid.".to_string(),
        ),
        StatusCode::BAD_REQUEST if text.starts_with("Failed to parse the request body as JSON") => {
            (
                "bad_request",
                "The request body isn't valid JSON.".to_string(),
            )
        }
        StatusCode::BAD_REQUEST => ("bad_request", "That request isn't valid.".to_string()),
        StatusCode::UNPROCESSABLE_ENTITY => (
            "validation_failed",
            match text.strip_prefix("Failed to deserialize the JSON body into the target type: ") {
                Some(detail) => {
                    format!("A value in the request is missing or the wrong kind: {detail}")
                }
                None => "A value in the request is missing or the wrong kind.".to_string(),
            },
        ),
        StatusCode::NOT_FOUND => ("not_found", "not found".to_string()),
        StatusCode::METHOD_NOT_ALLOWED => (
            "method_not_allowed",
            "That address doesn't take this kind of request.".to_string(),
        ),
        StatusCode::PAYLOAD_TOO_LARGE => (
            "payload_too_large",
            "That is too large to send.".to_string(),
        ),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => (
            "unsupported_media_type",
            "Send the request body as JSON, with Content-Type: application/json.".to_string(),
        ),
        s if s.is_server_error() => ("internal", "internal server error".to_string()),
        _ => ("bad_request", "That request isn't valid.".to_string()),
    };
    let body = json!({ "error": { "code": code, "message": message } }).to_string();
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    Response::from_parts(parts, Body::from(body))
}

/// A handler that panicked answers like any other server error, instead of
/// the connection just closing.
fn panicked(panic: Box<dyn Any + Send + 'static>) -> Response {
    let what = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("something that isn't text");
    tracing::error!("a request handler panicked: {what}");
    let mut res = error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "internal server error",
    );
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// The API under `/api` and the web interface, both under `BASE_PATH`.
pub fn router(state: AppState, config: &Config, web: Option<WebApp>) -> Router {
    // `net::hosted` is off until it's told, so a server built without
    // telling it would be a hosted Rollcall with no lock.
    assert_eq!(
        crate::net::hosted(),
        config.hosted,
        "call net::set_hosted(config.hosted) before building the app"
    );
    let metrics = state.clone();
    let mut app = Router::new()
        .nest("/api", api_at(state.clone(), Site::from_config(config)))
        // For Moonraker, the U1 firmware, SpoolPainter and SpoolSense, which speak Spoolman's API.
        .nest(
            "/spoolman",
            crate::spoolman::router(state, Site::from_config(config)),
        )
        // For Prometheus; 404 unless `METRICS_TOKEN` is set.
        .route(
            "/metrics",
            get(move |headers: HeaderMap| {
                let state = metrics.clone();
                async move { crate::metrics::serve(&state, &headers).await }
            }),
        );

    // Serve the built SvelteKit app, falling back to index.html for client
    // routes. Nothing under /api is one of those, however it is spelled
    // (`/api/` with nothing after it doesn't reach the nested router).
    if let Some(web) = web {
        app = app.fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
            let web = web.clone();
            async move {
                if uri.path() == "/api" || uri.path().starts_with("/api/") {
                    return api_response(unknown_path().await).await;
                }
                web.respond(&method, &uri, &headers)
            }
        });
    }

    if !config.base_path.is_empty() {
        app = under_base_path(config.base_path.clone(), app);
    }

    let cors = match config
        .cors_origin
        .as_deref()
        .and_then(|o| o.parse::<HeaderValue>().ok())
    {
        Some(origin) => CorsLayer::new()
            .allow_origin(origin)
            .allow_methods(AnyOrigin)
            .allow_headers(AnyOrigin)
            .expose_headers([paged::NEXT_CURSOR, paged::TOTAL_COUNT]),
        None => CorsLayer::new(),
    };

    let frame_ancestors = format!("frame-ancestors {}", config.frame_ancestors);
    app.layer(CatchPanicLayer::custom(panicked))
        .layer(middleware::map_response(move |res| {
            security_headers(res, frame_ancestors.clone())
        }))
        .layer(cors)
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http().make_span_with(request_span))
        // Added last, so it runs first: the id is there for the span, and
        // goes on every response, whatever made it.
        .layer(middleware::from_fn(request_id))
}

/// What Rollcall's pages may use of the browser: the camera, for scanning
/// barcodes, and nothing else that asks. Features not named here, such as
/// NFC for writing tags, keep the browser's default (the page itself).
const PERMISSIONS_POLICY: &str = "camera=(self), microphone=(), geolocation=(), payment=()";

/// Headers for every response: no MIME sniffing, no full URLs in Referer
/// to other sites, and only `FRAME_ANCESTORS` may frame Rollcall (against
/// clickjacking). A response's own Content-Security-Policy gets
/// `frame-ancestors` added to it. Pages also say which browser features
/// they use.
async fn security_headers(mut res: Response, frame_ancestors: String) -> Response {
    let h = res.headers_mut();
    let page = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if page {
        h.insert(
            "permissions-policy",
            HeaderValue::from_static(PERMISSIONS_POLICY),
        );
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    let csp = match h
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
    {
        Some(own) if own.contains("frame-ancestors") => None,
        Some(own) => Some(format!("{own}; {frame_ancestors}")),
        None => Some(frame_ancestors),
    };
    if let Some(csp) = csp.and_then(|c| HeaderValue::from_str(&c).ok()) {
        h.insert(header::CONTENT_SECURITY_POLICY, csp);
    }
    res
}

/// Serves `inner` under `base` (like `/rollcall`): the prefix is taken off
/// before `inner` sees the request, `/` redirects to the base path, and
/// anything else is a 404. `Router::nest` would miss `/rollcall/` itself.
fn under_base_path(base: String, inner: Router) -> Router {
    Router::new().fallback(move |req: Request| {
        let base = base.clone();
        let inner = inner.clone();
        async move {
            let path = req.uri().path();
            let rest = match path.strip_prefix(base.as_str()) {
                Some("") => "/".to_string(),
                Some(r) if r.starts_with('/') => r.to_string(),
                _ if path == "/" => {
                    return Redirect::temporary(&format!("{base}/")).into_response();
                }
                _ => return StatusCode::NOT_FOUND.into_response(),
            };
            let (mut parts, body) = req.into_parts();
            let rest = match parts.uri.query() {
                Some(q) => format!("{rest}?{q}"),
                None => rest,
            };
            parts.uri = match rest.parse() {
                Ok(uri) => uri,
                Err(_) => return StatusCode::BAD_REQUEST.into_response(),
            };
            match inner.oneshot(Request::from_parts(parts, body)).await {
                Ok(res) => res,
                Err(never) => match never {},
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    async fn boom() -> &'static str {
        panic!("a detail nobody outside should read")
    }

    #[tokio::test]
    async fn a_handler_that_panics_answers_with_the_json_500() {
        let app = Router::new()
            .route("/boom", get(boom))
            .route("/fine", get(|| async { "fine" }))
            .layer(CatchPanicLayer::custom(panicked));
        let get = |uri: &'static str| {
            let app = app.clone();
            async move {
                let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
                let res = app.oneshot(req).await.unwrap();
                let status = res.status();
                let body = res.into_body().collect().await.unwrap().to_bytes();
                (status, String::from_utf8_lossy(&body).to_string())
            }
        };
        let (status, body) = get("/boom").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body,
            r#"{"error":{"code":"internal","message":"internal server error"}}"#
        );
        // The server is still there for the next request.
        assert_eq!(get("/fine").await, (StatusCode::OK, "fine".to_string()));
    }

    #[test]
    fn a_spoolman_token_stays_out_of_the_log() {
        let uri: Uri = "/rollcall/spoolman/rcsm_abc123/api/v1/spool?limit=1"
            .parse()
            .unwrap();
        assert_eq!(
            logged_uri(&uri),
            "/rollcall/spoolman/…/api/v1/spool?limit=1"
        );
        let uri: Uri = "/api/spools?q=1".parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/spools?q=1");
    }

    #[test]
    fn a_connector_key_stays_out_of_the_log() {
        let key = format!("rch_{}", "ab".repeat(32));
        for (asked, logged) in [
            (
                format!("/api/connector/tunnel/{key}"),
                "/api/connector/tunnel/…",
            ),
            (
                format!("/rollcall/api/{key}/spools?limit=1"),
                "/rollcall/api/…/spools?limit=1",
            ),
            (
                format!("/spoolman/{key}/api/v1/spool"),
                "/spoolman/…/api/v1/spool",
            ),
            (
                format!("/api/connector/tunnel?key={key}&v=1"),
                "/api/connector/tunnel?key=…&v=1",
            ),
            (
                format!("/api/connector/tunnel?v=1&{key}"),
                "/api/connector/tunnel?v=1&…",
            ),
            (
                format!("/api/connector/tunnel?{key}=1"),
                "/api/connector/tunnel?…",
            ),
            (format!("/api/spools?q=Bearer%20{key}"), "/api/spools?q=…"),
        ] {
            let uri: Uri = asked.parse().unwrap();
            let logged_as = logged_uri(&uri);
            assert_eq!(logged_as, logged);
            assert!(!logged_as.contains("rch_"), "{logged_as}");
        }
        // The addresses connectors have are logged as they are.
        let uri: Uri = "/api/connectors/0190a1b2-0000-7000-8000-000000000000"
            .parse()
            .unwrap();
        assert_eq!(
            logged_uri(&uri),
            "/api/connectors/0190a1b2-0000-7000-8000-000000000000"
        );
        let uri: Uri = "/api/connector/pair".parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/connector/pair");
        let uri: Uri = "/api/search_cafe/x?search_beef=1".parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/search_cafe/x?search_beef=1");
        // A key cut short is still most of a key.
        let uri: Uri = format!("/api/x/{}", &key[..40]).parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/x/…");
    }

    #[test]
    fn sign_in_links_and_codes_stay_out_of_the_log() {
        let uri: Uri = "/api/open/tok_secret/benchy.3mf".parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/open/…/benchy.3mf");
        let uri: Uri = "/rollcall/etsy?code=abc123&state=xyz&shop=1"
            .parse()
            .unwrap();
        assert_eq!(logged_uri(&uri), "/rollcall/etsy?code=…&state=…&shop=1");
        let uri: Uri = "/api/library/open?token=t1".parse().unwrap();
        assert_eq!(logged_uri(&uri), "/api/library/open?token=…");
    }

    #[tokio::test]
    async fn plain_refusals_become_json_and_keep_their_status() {
        let res = (
            StatusCode::BAD_REQUEST,
            "Invalid URL: Cannot parse `abc` to a `Uuid`",
        )
            .into_response();
        let res = api_response(res).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        let body = res.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8_lossy(&body);
        assert!(body.contains(r#""code":"bad_request""#), "{body}");
        assert!(!body.contains("Uuid") && !body.contains("abc"), "{body}");

        // What a handler set on purpose is left alone.
        let mut res = Json(json!({ "ok": true })).into_response();
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=60"),
        );
        let res = api_response(res).await;
        assert_eq!(res.headers()[header::CACHE_CONTROL], "private, max-age=60");
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"ok":true}"#);
    }
}
