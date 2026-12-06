use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{InventoryStats, UsageQuery, UsageStats},
    repo::stats,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/stats", get(inventory))
        .route("/stats/usage", get(usage))
}

async fn inventory(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<InventoryStats>> {
    Ok(Json(stats::inventory_stats(&s.pool, me.id).await?))
}

async fn usage(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<UsageQuery>,
) -> AppResult<Json<UsageStats>> {
    let tz = stats::clock(q.tz.unwrap_or(0))?;
    Ok(Json(
        stats::usage(&s.pool, me.id, q.months.unwrap_or(12), tz).await?,
    ))
}
