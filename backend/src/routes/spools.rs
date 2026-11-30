use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{
        CreateSpool, PhotoOwner, SpoolFilter, SpoolView, UpdateSpool, WeightAdjustment,
        WeightEvent, WeightEventKind,
    },
    repo::{
        photos, prints, spool_csv,
        spools::{self, WeightChange},
    },
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{delete, get, post},
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/spools", get(list).post(create))
        .route("/spools/{id}", get(show).put(update).delete(remove))
        .route("/spools/{id}/weight", post(adjust_weight))
        .route("/spools/{id}/weight-events", get(history))
        .route("/spools/{id}/duplicates", get(duplicates))
        .route("/spools/{id}/merge", post(merge))
        .route("/spools/{id}/printer-tag", delete(unlink_printer_tag))
        .route("/spools/export.csv", get(export_csv))
        .route("/spools/scale", post(scale_reading))
        .route(
            "/spools/import",
            post(import_csv).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
}

/// Your own spools as CSV, for a spreadsheet.
async fn export_csv(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<impl IntoResponse> {
    let csv = spool_csv::export(&s.pool, me.id).await?;
    let name = format!(
        "rollcall-spools-{}.csv",
        chrono::Utc::now().format("%Y-%m-%d")
    );
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        csv,
    ))
}

#[derive(serde::Serialize)]
struct Imported {
    created: usize,
}

/// Adds spools from a CSV file sent as the request body. All or nothing:
/// a problem in any row adds none and names the lines.
async fn import_csv(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    body: String,
) -> AppResult<(StatusCode, Json<Imported>)> {
    let created = spool_csv::import(&s.pool, me.id, &body).await?;
    Ok((StatusCode::CREATED, Json(Imported { created })))
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(mut f): Query<SpoolFilter>,
    RawQuery(raw): RawQuery,
) -> AppResult<Json<Vec<SpoolView>>> {
    // Custom field filters: `field.<id>=value`.
    for (k, v) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        if let Some(id) = k.strip_prefix("field.") {
            let id = Uuid::parse_str(id)
                .map_err(|_| AppError::BadRequest(format!("unknown filter {k}")))?;
            f.fields.push((id, v.into_owned()));
        }
    }
    Ok(Json(spools::list_spools(&s.pool, me.id, &f).await?))
}

async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(spools::get_spool(&s.pool, me.id, id).await?))
}

async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<CreateSpool>,
) -> AppResult<(StatusCode, Json<SpoolView>)> {
    Ok((
        StatusCode::CREATED,
        Json(spools::create_spool(&s.pool, me.id, body).await?),
    ))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateSpool>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(spools::update_spool(&s.pool, me.id, id, body).await?))
}

async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let owner = PhotoOwner {
        spool_id: Some(id),
        ..Default::default()
    };
    let files = photos::file_names(&s.pool, &owner).await?;
    spools::delete_spool(&s.pool, me.id, id).await?;
    photos::remove_files(&s.uploads, &files).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/spools/{id}/printer-tag`: forgets the printer RFID tag
/// linked to the spool.
async fn unlink_printer_tag(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<SpoolView>> {
    spools::unlink_printer_tag(&s.pool, me.id, id).await?;
    Ok(Json(spools::get_spool(&s.pool, me.id, id).await?))
}

/// Your other entries of the same filament and spool size.
async fn duplicates(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<SpoolView>>> {
    Ok(Json(spools::duplicates(&s.pool, me.id, id).await?))
}

#[derive(Deserialize)]
struct MergeBody {
    spool_ids: Vec<Uuid>,
}

/// Folds `spool_ids` into this entry and deletes them.
async fn merge(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<MergeBody>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(
        spools::merge_spools(&s.pool, me.id, id, &body.spool_ids).await?,
    ))
}

async fn adjust_weight(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<WeightAdjustment>,
) -> AppResult<Json<WeightChange>> {
    // A print logged by hand shows on the prints page too, and undoing a
    // print's event puts the print back.
    match (body.kind, body.undoes) {
        (WeightEventKind::Print, _) => {
            return Ok(Json(prints::log_by_hand(&s.pool, me.id, id, &body).await?));
        }
        (WeightEventKind::Correction, Some(event)) => {
            if let Some(change) = prints::undo_event(&s.pool, me.id, id, event).await? {
                return Ok(Json(change));
            }
        }
        _ => {}
    }
    Ok(Json(spools::adjust_weight(&s.pool, me.id, id, body).await?))
}

/// `POST /api/spools/scale`: a scale's reading for the spool whose tag it read.
async fn scale_reading(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<crate::repo::scale::ScaleReading>,
) -> AppResult<Json<crate::repo::scale::ScaleResult>> {
    Ok(Json(crate::repo::scale::weigh(&s.pool, me.id, body).await?))
}

#[derive(Deserialize)]
struct HistoryQuery {
    limit: Option<i64>,
}

async fn history(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<HistoryQuery>,
) -> AppResult<Json<Vec<WeightEvent>>> {
    Ok(Json(
        spools::weight_history(&s.pool, me.id, id, q.limit.unwrap_or(50)).await?,
    ))
}
