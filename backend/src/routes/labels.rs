use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{LabelTemplate, SaveLabelTemplate},
    repo::labels,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/label-templates", get(list).post(create))
        .route("/label-templates/{id}", put(update).delete(remove))
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<LabelTemplate>>> {
    Ok(Json(labels::list(&s.pool, me.id).await?))
}

async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveLabelTemplate>,
) -> AppResult<(StatusCode, Json<LabelTemplate>)> {
    Ok((
        StatusCode::CREATED,
        Json(labels::create(&s.pool, me.id, body).await?),
    ))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveLabelTemplate>,
) -> AppResult<Json<LabelTemplate>> {
    Ok(Json(labels::update(&s.pool, me.id, id, body).await?))
}

async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    labels::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
