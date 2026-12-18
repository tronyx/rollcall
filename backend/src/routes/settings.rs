use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{AppSettings, NewPrinter, Printer, StorageUse},
    repo::{settings, storage},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .merge(area(
            "Settings",
            OpenApiRouter::default()
                .routes(routes!(show, update))
                .routes(routes!(storage_use)),
        ))
        .merge(area(
            "Printers",
            OpenApiRouter::default()
                .routes(routes!(printers, create_printer))
                .routes(routes!(update_printer, delete_printer)),
        ))
}

#[utoipa::path(
    get,
    path = "/settings",
    summary = "Your settings",
    responses((status = 200, body = AppSettings)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<AppSettings>> {
    Ok(Json(settings::get_settings(&s.pool, me.id).await?))
}

/// `GET /api/storage`: the room your photos and uploaded model files take.
#[utoipa::path(
    get,
    path = "/storage",
    summary = "The room your photos and uploaded model files take",
    responses((status = 200, body = StorageUse)),
)]
async fn storage_use(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<StorageUse>> {
    Ok(Json(storage::usage(&s.pool, me.id).await?))
}

#[utoipa::path(
    put,
    path = "/settings",
    summary = "Change your settings",
    responses((status = 200, body = AppSettings)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<AppSettings>,
) -> AppResult<Json<AppSettings>> {
    Ok(Json(settings::update_settings(&s.pool, me.id, body).await?))
}

#[utoipa::path(
    get,
    path = "/printers",
    summary = "Your printers",
    responses((status = 200, body = [Printer])),
)]
async fn printers(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Printer>>> {
    Ok(Json(settings::list_printers(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/printers",
    summary = "Add a printer",
    responses((status = 201, body = Printer)),
)]
async fn create_printer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewPrinter>,
) -> AppResult<(StatusCode, Json<Printer>)> {
    Ok((
        StatusCode::CREATED,
        Json(settings::save_printer(&s.pool, me.id, None, body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/printers/{id}",
    summary = "Change a printer",
    responses((status = 200, body = Printer)),
)]
async fn update_printer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPrinter>,
) -> AppResult<Json<Printer>> {
    Ok(Json(
        settings::save_printer(&s.pool, me.id, Some(id), body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/printers/{id}",
    summary = "Delete a printer",
    responses((status = 204)),
)]
async fn delete_printer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    // Its picture goes with it: the row by the cascade, the file here.
    let owner = crate::models::PhotoOwner {
        printer_id: Some(id),
        ..Default::default()
    };
    let files = crate::repo::photos::file_names(&s.pool, &owner).await?;
    settings::delete_printer(&s.pool, me.id, id).await?;
    crate::repo::photos::remove_files(&s.uploads, &files).await;
    s.printers.stop(id).await;
    Ok(StatusCode::NO_CONTENT)
}
