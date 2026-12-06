use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{LabelTemplate, SaveLabelTemplate},
    repo::labels,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Label templates",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(update, remove)),
    )
}

#[utoipa::path(
    get,
    path = "/label-templates",
    summary = "Your label templates",
    responses((status = 200, body = [LabelTemplate])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<LabelTemplate>>> {
    Ok(Json(labels::list(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/label-templates",
    summary = "Add a label template",
    request_body = SaveLabelTemplate,
    responses((status = 201, body = LabelTemplate)),
)]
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

#[utoipa::path(
    put,
    path = "/label-templates/{id}",
    summary = "Change a label template",
    request_body = SaveLabelTemplate,
    responses((status = 200, body = LabelTemplate)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveLabelTemplate>,
) -> AppResult<Json<LabelTemplate>> {
    Ok(Json(labels::update(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/label-templates/{id}",
    summary = "Delete a label template",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    labels::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
