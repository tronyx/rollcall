use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::reorder::{self, Outlook},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Reorder",
        OpenApiRouter::default()
            .routes(routes!(outlook))
            .routes(routes!(save_settings))
            .routes(routes!(skip)),
    )
}

/// `GET /api/reorder/outlook`: how long the filaments and materials you
/// have been using last at the pace you use them.
#[utoipa::path(
    get,
    path = "/reorder/outlook",
    summary = "How long your filaments and materials last at the pace you use them",
    responses((status = 200, body = Outlook)),
)]
async fn outlook(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Outlook>> {
    Ok(Json(reorder::outlook(&s.pool, me.id).await?))
}

/// How many days before a filament runs out it goes on the reorder list;
/// 0 for never.
#[derive(Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = ReorderSettings)]
struct Settings {
    days_ahead: i32,
}

/// `PUT /api/reorder/settings`: how many days before a filament runs out
/// it goes on the reorder list; 0 for never.
#[utoipa::path(
    put,
    path = "/reorder/settings",
    summary = "Say how many days before a filament runs out it goes on the reorder list",
    request_body = Settings,
    responses((status = 200, body = Settings)),
)]
async fn save_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<Settings>,
) -> AppResult<Json<Settings>> {
    let days_ahead = reorder::set_days_ahead(&s.pool, me.id, body.days_ahead).await?;
    Ok(Json(Settings { days_ahead }))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = ReorderSkip)]
struct Skip {
    skip: bool,
}

/// `PUT /api/reorder/skip/{filament id}`: stop (or start again) suggesting
/// a filament when it's about to run out.
#[utoipa::path(
    put,
    path = "/reorder/skip/{id}",
    summary = "Stop (or start again) suggesting a filament that is about to run out",
    request_body = Skip,
    responses((status = 204)),
)]
async fn skip(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Skip>,
) -> AppResult<StatusCode> {
    reorder::set_skipped(&s.pool, me.id, id, body.skip).await?;
    Ok(StatusCode::NO_CONTENT)
}
