use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::barcodes::{self, ScanResult},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/barcodes/{code}", get(lookup).put(link).delete(unlink))
        .route("/filaments/{id}/barcodes", get(of_filament))
}

/// What a scanned code is: a spool's label, or a filament you linked it to.
async fn lookup(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(code): Path<String>,
) -> AppResult<Json<ScanResult>> {
    Ok(Json(barcodes::lookup(&s.pool, me.id, &code).await?))
}

#[derive(Deserialize)]
struct LinkBody {
    filament_id: Uuid,
}

/// Links the code to one of your filaments.
async fn link(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(code): Path<String>,
    Json(body): Json<LinkBody>,
) -> AppResult<Json<ScanResult>> {
    Ok(Json(
        barcodes::link(&s.pool, me.id, &code, body.filament_id).await?,
    ))
}

async fn unlink(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(code): Path<String>,
) -> AppResult<StatusCode> {
    barcodes::unlink(&s.pool, me.id, &code).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The codes linked to a filament of yours.
async fn of_filament(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<String>>> {
    Ok(Json(barcodes::of_filament(&s.pool, me.id, id).await?))
}
