use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    catalog::{Entry, Status},
    error::{AppError, AppResult},
};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area("Catalog", OpenApiRouter::default().routes(routes!(search)))
}

#[derive(Deserialize, utoipa::IntoParams)]
struct Search {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

/// What `GET /api/catalog` answers.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = CatalogResults)]
struct Found {
    /// False when the catalog is turned off (`CATALOG_URLS`,
    /// `SPOOLMANDB_URLS` and `ROLLCALLDB_URLS` are all `off`): there is
    /// nothing to search, and the other fields are empty.
    enabled: bool,
    results: Vec<Entry>,
    /// The first source that loaded.
    status: Option<Status>,
    /// Every source that loaded, in order.
    sources: Vec<Status>,
    /// The GitHub repository whose issue forms "Share this filament" and
    /// "Suggest a correction" open, like `https://github.com/tronyx/rollcalldb`
    /// (`ROLLCALLDB_SHARE_REPO`). Null when sharing or the catalog is
    /// turned off.
    share_url: Option<String>,
}

/// `GET /api/catalog?q=prusament galaxy black`: colors from the community
/// filament catalog, to fill in a new spool. With the catalog turned off
/// it answers 200 with `enabled: false` and no results, so a page can ask
/// whether there is a catalog without an error in the browser's console.
#[utoipa::path(
    get,
    path = "/catalog",
    summary = "Search the community filament catalog",
    params(Search),
    responses((status = 200, body = Found)),
)]
async fn search(
    State(s): State<AppState>,
    _: CurrentUser,
    Query(p): Query<Search>,
) -> AppResult<Json<Found>> {
    if !s.catalog.enabled() {
        return Ok(Json(Found {
            enabled: false,
            results: Vec::new(),
            status: None,
            sources: Vec::new(),
            share_url: None,
        }));
    }
    if p.q.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "search for up to 200 characters".into(),
        ));
    }
    let limit = p.limit.unwrap_or(30).clamp(1, 100);
    match s.catalog.search(&p.q, limit).await {
        Ok(r) => Ok(Json(Found {
            enabled: true,
            results: r.results,
            status: Some(r.status),
            sources: r.sources,
            share_url: s.catalog.share_url().map(String::from),
        })),
        Err(e) => {
            tracing::warn!("filament catalog: {e:#}");
            Err(AppError::Unavailable(
                "The filament catalog can't be reached right now. Try again later, or enter the details yourself.".into(),
            ))
        }
    }
}
