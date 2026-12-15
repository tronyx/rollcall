use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::barcodes::{self, CatalogMatch, ScanResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Barcodes",
        OpenApiRouter::default()
            .routes(routes!(lookup, link, unlink))
            .routes(routes!(of_filament)),
    )
}

/// What a scanned code is: a spool's label, or a filament you linked it to.
#[utoipa::path(
    get,
    path = "/barcodes/{code}",
    summary = "What a scanned code is",
    responses((status = 200, body = ScanResult)),
)]
async fn lookup(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(code): Path<String>,
) -> AppResult<Json<ScanResult>> {
    let mut found = barcodes::lookup(&s.pool, me.id, &code).await?;
    // A box Rollcall doesn't know yet: is it in the catalog?
    if found.spool_id.is_none() && found.filament.is_none() {
        found.catalog = s
            .catalog
            .by_barcode(&found.code)
            .await
            .into_iter()
            .map(|(entry, size)| CatalogMatch { entry, size })
            .collect();
    }
    Ok(Json(found))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = LinkBarcode)]
struct LinkBody {
    filament_id: Uuid,
}

/// Links the code to one of your filaments.
#[utoipa::path(
    put,
    path = "/barcodes/{code}",
    summary = "Link a code to one of your filaments",
    responses((status = 200, body = ScanResult)),
)]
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

#[utoipa::path(
    delete,
    path = "/barcodes/{code}",
    summary = "Forget a code",
    responses((status = 204)),
)]
async fn unlink(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(code): Path<String>,
) -> AppResult<StatusCode> {
    barcodes::unlink(&s.pool, me.id, &code).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The codes linked to a filament of yours.
#[utoipa::path(
    get,
    path = "/filaments/{id}/barcodes",
    summary = "The codes linked to a filament",
    responses((status = 200, body = [String])),
)]
async fn of_filament(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<String>>> {
    Ok(Json(barcodes::of_filament(&s.pool, me.id, id).await?))
}
