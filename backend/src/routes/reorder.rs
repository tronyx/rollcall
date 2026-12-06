use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::reorder::{self, Outlook},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/reorder/outlook", get(outlook))
        .route("/reorder/settings", put(save_settings))
        .route("/reorder/skip/{id}", put(skip))
}

/// `GET /api/reorder/outlook`: how long the filaments and materials you
/// have been using last at the pace you use them.
async fn outlook(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Outlook>> {
    Ok(Json(reorder::outlook(&s.pool, me.id).await?))
}

#[derive(Deserialize)]
struct Settings {
    days_ahead: i32,
}

/// `PUT /api/reorder/settings`: how many days before a filament runs out
/// it goes on the reorder list; 0 for never.
async fn save_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<Settings>,
) -> AppResult<Json<serde_json::Value>> {
    let days = reorder::set_days_ahead(&s.pool, me.id, body.days_ahead).await?;
    Ok(Json(serde_json::json!({ "days_ahead": days })))
}

#[derive(Deserialize)]
struct Skip {
    skip: bool,
}

/// `PUT /api/reorder/skip/{filament id}`: stop (or start again) suggesting
/// a filament when it's about to run out.
async fn skip(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Skip>,
) -> AppResult<StatusCode> {
    reorder::set_skipped(&s.pool, me.id, id, body.skip).await?;
    Ok(StatusCode::NO_CONTENT)
}
