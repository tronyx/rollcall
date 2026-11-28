use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{CustomField, SaveCustomField, SpoolView},
    repo::custom,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/custom-fields", get(list).post(create))
        .route("/custom-fields/{id}", put(update).delete(remove))
        .route("/spools/{id}/custom", put(set_values))
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<CustomField>>> {
    Ok(Json(custom::list(&s.pool, me.id).await?))
}

async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveCustomField>,
) -> AppResult<(StatusCode, Json<CustomField>)> {
    Ok((
        StatusCode::CREATED,
        Json(custom::create(&s.pool, me.id, body).await?),
    ))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveCustomField>,
) -> AppResult<Json<CustomField>> {
    Ok(Json(custom::update(&s.pool, me.id, id, body).await?))
}

async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    custom::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `{ "<field id>": "value" or null }`. Fields left out keep their values.
async fn set_values(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<HashMap<Uuid, Option<serde_json::Value>>>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(custom::set_values(&s.pool, me.id, id, body).await?))
}
