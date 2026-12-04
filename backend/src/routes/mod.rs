use crate::web::WebApp;
use crate::{AppState, config::Config};
use axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use serde_json::json;
use tower::ServiceExt;
use tower_http::{
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

mod activity;
mod ai;
mod auth;
mod backups;
mod barcodes;
mod catalog;
mod connections;
mod custom;
mod equipment;
mod filaments;
mod humidity;
mod labels;
mod library;
mod lookups;
mod notifications;
mod photos;
mod prints;
mod projects;
mod settings;
mod spools;
mod stats;
mod tuned;
mod update;

/// Refuses a local network `target` (a printer address or channel URL) for
/// a non-admin while an admin has turned that off.
pub(crate) async fn check_target(
    s: &AppState,
    me: &crate::models::User,
    target: Option<&str>,
) -> crate::error::AppResult<()> {
    let Some(target) = target.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(());
    };
    if me.is_admin || crate::repo::accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    if crate::net::reaches_local_network(target).await {
        return Err(crate::error::AppError::Forbidden(
            "An admin has turned off local network addresses for non-admins. Use a public \
             address, or ask an admin."
                .into(),
        ));
    }
    Ok(())
}

/// API routes only; used by `router` and by integration tests. Everything
/// but health and signing in needs a session cookie or an API token.
pub fn api(state: AppState) -> Router {
    let protected = Router::new()
        .merge(auth::routes())
        .merge(activity::routes())
        .merge(ai::routes())
        .merge(backups::routes())
        .merge(spools::routes())
        .merge(custom::routes())
        .merge(filaments::routes())
        .merge(barcodes::routes())
        .merge(lookups::routes())
        .merge(notifications::routes())
        .merge(stats::routes())
        .merge(settings::routes())
        .merge(connections::routes())
        .merge(tuned::routes())
        .merge(update::routes())
        .merge(humidity::routes())
        .merge(equipment::routes())
        .merge(photos::routes())
        .merge(prints::routes())
        .merge(projects::routes())
        .merge(labels::routes())
        .merge(library::routes())
        .merge(catalog::routes())
        .merge(crate::mcp::routes())
        .route("/events", get(crate::events::stream))
        // Layers added later run first, so `announce` sees the signed-in user.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::events::announce,
        ))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::auth::require_user,
        ));
    Router::new()
        .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .merge(auth::public_routes())
        .merge(library::public_routes())
        .merge(protected)
        .with_state(state)
}

/// The API under `/api` and the web interface, both under `BASE_PATH`.
pub fn router(state: AppState, config: &Config, web: Option<WebApp>) -> Router {
    let mut app = Router::new().nest("/api", api(state));

    // Serve the built SvelteKit app, falling back to index.html for client routes.
    if let Some(web) = web {
        app = app.fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
            let web = web.clone();
            async move { web.respond(&method, &uri, &headers) }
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
            .allow_methods(Any)
            .allow_headers(Any),
        None => CorsLayer::new(),
    };

    let frame_ancestors = format!("frame-ancestors {}", config.frame_ancestors);
    app.layer(middleware::map_response(move |res| {
        security_headers(res, frame_ancestors.clone())
    }))
    .layer(cors)
    .layer(CompressionLayer::new())
    .layer(TraceLayer::new_for_http())
}

/// Headers for every response: no MIME sniffing, no full URLs in Referer
/// to other sites, and only `FRAME_ANCESTORS` may frame Rollcall (against
/// clickjacking). A response's own Content-Security-Policy gets
/// `frame-ancestors` added to it.
async fn security_headers(mut res: Response, frame_ancestors: String) -> Response {
    let h = res.headers_mut();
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
