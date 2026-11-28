use crate::{
    AppState,
    auth::CurrentUser,
    catalog::SearchResult,
    error::{AppError, AppResult},
};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::Deserialize;

pub fn routes() -> Router<AppState> {
    Router::new().route("/catalog", get(search))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

/// `GET /api/catalog?q=prusament galaxy black`: colors from the community
/// filament catalog, to fill in a new spool.
async fn search(
    State(s): State<AppState>,
    _: CurrentUser,
    Query(p): Query<Search>,
) -> AppResult<Json<SearchResult>> {
    if !s.catalog.enabled() {
        return Err(AppError::NotFound("filament catalog"));
    }
    if p.q.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "search for up to 200 characters".into(),
        ));
    }
    let limit = p.limit.unwrap_or(30).clamp(1, 100);
    match s.catalog.search(&p.q, limit).await {
        Ok(r) => Ok(Json(r)),
        Err(e) => {
            tracing::warn!("filament catalog: {e:#}");
            Err(AppError::Unavailable(
                "The filament catalog can't be reached right now. Try again later, or enter the details yourself.".into(),
            ))
        }
    }
}
