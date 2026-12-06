use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{SaveTunedSettings, TunedSettings},
    repo::tuned,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    crate::openapi::area(
        "Tuned settings",
        OpenApiRouter::default()
            .routes(routes!(list, save))
            .routes(routes!(remove)),
    )
}

#[utoipa::path(
    get,
    path = "/filaments/{id}/tuned",
    summary = "Your tested settings for a filament",
    responses((status = 200, body = [TunedSettings])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<TunedSettings>>> {
    Ok(Json(tuned::list_for_filament(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/filaments/{id}/tuned",
    summary = "Save tested settings for a filament, for a printer and nozzle size",
    request_body = SaveTunedSettings,
    responses((status = 200, body = TunedSettings)),
)]
async fn save(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveTunedSettings>,
) -> AppResult<Json<TunedSettings>> {
    Ok(Json(tuned::save(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/tuned/{id}",
    summary = "Delete tested settings",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    tuned::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
