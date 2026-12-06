use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{
        BatchAction, BatchFailure, BatchResult, CreateSpool, MoveSpool, MovedSpools, PhotoOwner,
        SpoolBatch, SpoolFilter, SpoolView, UpdateSpool, WeightAdjustment, WeightEvent,
        WeightEventKind,
    },
    repo::{
        activity::{self, Action},
        photos, prints, spool_csv,
        spool_page::{self, SpoolPaging, SpoolSummary},
        spools::{self, WeightChange},
    },
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/spools", get(list).post(create))
        .route("/spools/summary", get(summary))
        .route("/spools/batch", post(batch))
        .route("/spools/{id}", get(show).put(update).delete(remove))
        .route("/spools/{id}/favorite", put(favorite))
        .route("/spools/{id}/move", post(move_to))
        .route("/spools/{id}/weight", post(adjust_weight))
        .route("/spools/{id}/weight-events", get(history))
        .route("/spools/{id}/duplicates", get(duplicates))
        .route("/spools/{id}/merge", post(merge))
        .route("/spools/{id}/split", post(split))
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
/// the rows are checked first and then added in one transaction, so a
/// problem in any row, whenever it shows, adds none and names the line.
async fn import_csv(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    body: String,
) -> AppResult<(StatusCode, Json<Imported>)> {
    let created = spool_csv::import(&s.pool, me.id, &body).await?;
    Ok((StatusCode::CREATED, Json(Imported { created })))
}

/// Custom field filters, from `field.<id>=value` in the query string.
fn field_filters(f: &mut SpoolFilter, raw: Option<String>) -> AppResult<()> {
    for (k, v) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        if let Some(id) = k.strip_prefix("field.") {
            let id = Uuid::parse_str(id)
                .map_err(|_| AppError::BadRequest(format!("unknown filter {k}")))?;
            f.fields.push((id, v.into_owned()));
        }
    }
    Ok(())
}

/// `GET /api/spools`: the answer is the array it always was. With `limit`
/// it is one page of it; `X-Next-Cursor` says there is more, and
/// `X-Total-Count` how many match in all.
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(mut f): Query<SpoolFilter>,
    Query(paging): Query<SpoolPaging>,
    RawQuery(raw): RawQuery,
) -> AppResult<Response> {
    field_filters(&mut f, raw)?;
    let page = spool_page::page_spools(&s.pool, me.id, &f, &paging).await?;
    Ok(super::paged::paged(page))
}

/// `GET /api/spools/summary`: counts over every spool the same filters match.
async fn summary(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(mut f): Query<SpoolFilter>,
    Query(paging): Query<SpoolPaging>,
    RawQuery(raw): RawQuery,
) -> AppResult<Json<SpoolSummary>> {
    field_filters(&mut f, raw)?;
    Ok(Json(
        spool_page::summary(&s.pool, me.id, &f, &paging).await?,
    ))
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
    let spool = spools::create_spool(&s.pool, me.id, body).await?;
    let detail = activity::added(&spool);
    activity::spool(&s.pool, Some(me.id), &spool, Action::Added, Some(detail)).await;
    Ok((StatusCode::CREATED, Json(spool)))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateSpool>,
) -> AppResult<Json<SpoolView>> {
    let before = spools::get_spool(&s.pool, me.id, id).await?;
    let after = spools::update_spool(&s.pool, me.id, id, body).await?;
    if let Some((action, detail)) = activity::changes(&before, &after) {
        activity::spool(&s.pool, Some(me.id), &after, action, Some(detail)).await;
    }
    Ok(Json(after))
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
    let before = spools::get_spool(&s.pool, me.id, id).await?;
    spools::delete_spool(&s.pool, me.id, id).await?;
    activity::spool(&s.pool, Some(me.id), &before, Action::Deleted, None).await;
    photos::remove_files(&s.uploads, &files).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FavoriteBody {
    favorite: bool,
}

/// `PUT /api/spools/{id}/favorite`: star a spool, or take its star off.
async fn favorite(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<FavoriteBody>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(
        spools::set_favorite(&s.pool, me.id, id, body.favorite).await?,
    ))
}

/// `POST /api/spools/{id}/move`: puts the spool in a location and, when
/// asked, moves the spools already there out of its way (to where it came
/// from, or somewhere else) in the same step, all or nothing.
async fn move_to(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<MoveSpool>,
) -> AppResult<Json<MovedSpools>> {
    let (moved, befores) = spools::move_spool(&s.pool, me.id, id, body).await?;
    let afters = std::iter::once(&moved.spool).chain(&moved.moved_out);
    for (before, after) in befores.iter().zip(afters) {
        if let Some((action, detail)) = activity::changes(before, after) {
            activity::spool(&s.pool, Some(me.id), after, action, Some(detail)).await;
        }
    }
    Ok(Json(moved))
}

/// The most spools one batch changes.
const MAX_BATCH: usize = 500;

/// `POST /api/spools/batch`: moves, sets the status of, stars or deletes
/// several spools. Each is changed as it would be on its own, so a spool
/// you may only view is skipped and named in `failed`; the rest still change.
async fn batch(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SpoolBatch>,
) -> AppResult<Json<BatchResult>> {
    if body.ids.is_empty() || body.ids.len() > MAX_BATCH {
        return Err(AppError::BadRequest(format!(
            "Pick between 1 and {MAX_BATCH} spools."
        )));
    }
    let mut ids = body.ids;
    ids.sort();
    ids.dedup();
    let mut out = BatchResult::default();
    for id in ids {
        match batch_one(&s, me.id, id, &body.action).await {
            Ok(()) => out.changed += 1,
            Err(e) => {
                let error = match e {
                    AppError::Database(_) | AppError::Internal(_) => {
                        tracing::error!("batch change to spool {id}: {e:#}");
                        "Something went wrong changing it.".to_string()
                    }
                    e => e.to_string(),
                };
                out.failed.push(BatchFailure { id, error });
            }
        }
    }
    Ok(Json(out))
}

async fn batch_one(s: &AppState, me: Uuid, id: Uuid, action: &BatchAction) -> AppResult<()> {
    let before = spools::get_spool(&s.pool, me, id).await?;
    match action {
        BatchAction::Favorite { favorite } => {
            spools::set_favorite(&s.pool, me, id, *favorite).await?;
        }
        BatchAction::Move { location_id } => {
            if before.location_id == *location_id {
                return Ok(());
            }
            let mut change = spools::as_update(&before);
            change.location_id = *location_id;
            let after = spools::update_spool(&s.pool, me, id, change).await?;
            if let Some((action, detail)) = activity::changes(&before, &after) {
                activity::spool(&s.pool, Some(me), &after, action, Some(detail)).await;
            }
        }
        BatchAction::Status { status } => {
            if before.status == *status {
                return Ok(());
            }
            let mut change = spools::as_update(&before);
            change.status = *status;
            let after = spools::update_spool(&s.pool, me, id, change).await?;
            if let Some((action, detail)) = activity::changes(&before, &after) {
                activity::spool(&s.pool, Some(me), &after, action, Some(detail)).await;
            }
        }
        BatchAction::Delete => {
            let owner = PhotoOwner {
                spool_id: Some(id),
                ..Default::default()
            };
            let files = photos::file_names(&s.pool, &owner).await?;
            spools::delete_spool(&s.pool, me, id).await?;
            activity::spool(&s.pool, Some(me), &before, Action::Deleted, None).await;
            photos::remove_files(&s.uploads, &files).await;
        }
    }
    Ok(())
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
    let merged = spools::merge_spools(&s.pool, me.id, id, &body.spool_ids).await?;
    let n = body.spool_ids.len();
    let detail = format!(
        "folded in {n} other {}, now {} spools",
        if n == 1 { "entry" } else { "entries" },
        merged.spool_count
    );
    activity::spool(&s.pool, Some(me.id), &merged, Action::Merged, Some(detail)).await;
    Ok(Json(merged))
}

/// Takes one spool out of this entry into its own; returns the new entry.
async fn split(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<SpoolView>)> {
    let new = spools::split_spool(&s.pool, me.id, id).await?;
    activity::spool(
        &s.pool,
        Some(me.id),
        &new,
        Action::Split,
        Some("took one spool out of its entry".into()),
    )
    .await;
    Ok((StatusCode::CREATED, Json(new)))
}

async fn adjust_weight(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<WeightAdjustment>,
) -> AppResult<Json<WeightChange>> {
    // A print logged by hand shows on the prints page too, and undoing a
    // print's event puts the print back.
    let change = match (body.kind, body.undoes) {
        (WeightEventKind::Print, _) => Some(prints::log_by_hand(&s.pool, me.id, id, &body).await?),
        (WeightEventKind::Correction, Some(event)) => {
            prints::undo_event(&s.pool, me.id, id, event).await?
        }
        _ => None,
    };
    let change = match change {
        Some(c) => c,
        None => spools::adjust_weight(&s.pool, me.id, id, body).await?,
    };
    let detail = activity::weight(&change.event);
    activity::spool(
        &s.pool,
        Some(me.id),
        &change.spool,
        Action::Weight,
        Some(detail),
    )
    .await;
    Ok(Json(change))
}

/// `POST /api/spools/scale`: a scale's reading for the spool whose tag it read.
async fn scale_reading(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<crate::repo::scale::ScaleReading>,
) -> AppResult<Json<crate::repo::scale::ScaleResult>> {
    let result = crate::repo::scale::weigh(&s.pool, me.id, body).await?;
    if result.changed {
        let detail = format!(
            "weighed on the scale, {} g left",
            result.spool.remaining_weight_g.round_dp(0).normalize()
        );
        activity::spool(
            &s.pool,
            Some(me.id),
            &result.spool,
            Action::Weight,
            Some(detail),
        )
        .await;
    }
    Ok(Json(result))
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
