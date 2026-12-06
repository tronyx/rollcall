use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{CustomField, SaveCustomField, SpoolView},
    repo::custom,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use std::collections::HashMap;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Custom fields",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(update, remove))
            .routes(routes!(set_values)),
    )
}

#[utoipa::path(
    get,
    path = "/custom-fields",
    summary = "Your custom fields",
    responses((status = 200, body = [CustomField])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<CustomField>>> {
    Ok(Json(custom::list(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/custom-fields",
    summary = "Add a custom field",
    request_body = SaveCustomField,
    responses((status = 201, body = CustomField)),
)]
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

#[utoipa::path(
    put,
    path = "/custom-fields/{id}",
    summary = "Change a custom field",
    request_body = SaveCustomField,
    responses((status = 200, body = CustomField)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveCustomField>,
) -> AppResult<Json<CustomField>> {
    Ok(Json(custom::update(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/custom-fields/{id}",
    summary = "Delete a custom field",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    custom::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `{ "<field id>": "value" or null }`. Fields left out keep their values.
#[utoipa::path(
    put,
    path = "/spools/{id}/custom",
    summary = "Set a spool's custom field values",
    request_body(content = HashMap<Uuid, Option<serde_json::Value>>, description = "`{\"<field id>\": value or null}`. Fields left out keep their values."),
    responses((status = 200, body = SpoolView)),
)]
async fn set_values(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<HashMap<Uuid, Option<serde_json::Value>>>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(custom::set_values(&s.pool, me.id, id, body).await?))
}
