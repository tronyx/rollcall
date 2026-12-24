use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{InventoryStats, SlicerAccuracy, UsageQuery, UsageStats},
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
            .routes(routes!(slicer_accuracy))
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
    path = "/stats/slicer-accuracy",
    summary = "How far the slicer's grams were from what the scale saw",
    description = "Pairs of weigh-ins of your own spools with only prints between them, \
                   by filament and printer. The slicer said the prints' grams; the scale saw \
                   the drop between the two readings. A pair with a quick deduct, a \
                   correction or a refill between, a print undone since, or under 20 g from \
                   the slicer is left out. Two weigh-ins in a row count as the later one, and \
                   one taken while a print of the spool ran is passed over. `skipped` counts \
                   pairs left out as bad readings. A pair counts in the months of its second \
                   weigh-in.",
    params(UsageQuery),
    responses((status = 200, body = SlicerAccuracy)),
)]
async fn slicer_accuracy(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<UsageQuery>,
) -> AppResult<Json<SlicerAccuracy>> {
    let tz = stats::clock(q.tz.unwrap_or(0))?;
    Ok(Json(
        stats::slicer_accuracy(&s.pool, me.id, q.months.unwrap_or(12), tz).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/stats/stores",
    summary = "The stores and people you've got filament or equipment from",
    description = "Each name you've typed in a spool's or an equipment item's From, \
                   once, most used first. Forms suggest these beside a built-in list of stores.",
    responses((status = 200, body = [String])),
)]
async fn stores(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<String>>> {
    Ok(Json(stats::stores(&s.pool, me.id).await?))
}
