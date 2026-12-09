use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{InventoryStats, UsageQuery, UsageStats},
    repo::stats,
};
use axum::{
    Json,
    extract::{Query, State},
};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Statistics",
        OpenApiRouter::default()
            .routes(routes!(inventory))
            .routes(routes!(usage))
            .routes(routes!(stores)),
    )
}

#[utoipa::path(
    get,
    path = "/stats",
    summary = "What you have: totals by material, brand and location",
    responses((status = 200, body = InventoryStats)),
)]
async fn inventory(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<InventoryStats>> {
    Ok(Json(stats::inventory_stats(&s.pool, me.id).await?))
}

#[utoipa::path(
    get,
    path = "/stats/usage",
    summary = "What you used: filament and cost over time",
    params(UsageQuery),
    responses((status = 200, body = UsageStats)),
)]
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

#[utoipa::path(
    get,
    path = "/stats/stores",
    summary = "The stores and people you've got filament or equipment from",
    description = "Each name you've typed in a spool's or an equipment item's From, \
                   once, most used first. Forms suggest these beside a built-in list of stores.",
    responses((status = 200, body = Vec<String>)),
)]
async fn stores(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<String>>> {
    Ok(Json(stats::stores(&s.pool, me.id).await?))
}
