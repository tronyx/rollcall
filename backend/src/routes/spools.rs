use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{
        BatchAction, BatchFailure, BatchResult, CreateSpool, MoveSpool, MovedSpools, NewFilament,
        PhotoOwner, SpoolBatch, SpoolFilter, SpoolView, UpdateSpool, WeightAdjustment, WeightEvent,
        WeightEventKind,
    },
    repo::{
        activity::{self, Action},
        filaments, photos, prints, spool_csv,
        spool_page::{self, SpoolPaging, SpoolSummary},
        spool_tags,
        spools::{self, WeightChange},
    },
};
use axum::{
    Json,
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Spools",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(summary))
            .routes(routes!(batch))
            .routes(routes!(show, update, remove))
            .routes(routes!(favorite))
            .routes(routes!(move_to))
            .routes(routes!(adjust_weight))
            .routes(routes!(checked))
            .routes(routes!(history))
            .routes(routes!(duplicates))
            .routes(routes!(merge))
            .routes(routes!(split))
            .routes(routes!(own_filament))
            .routes(routes!(shelve))
            .routes(routes!(unlink_printer_tag))
            .routes(routes!(link_tag))
            .routes(routes!(unlink_tag))
            .routes(routes!(by_tag))
            .routes(routes!(export_csv))
            .routes(routes!(scale_reading))
            .routes(routes!(import_csv).layer(DefaultBodyLimit::max(10 * 1024 * 1024))),
    )
}

/// Your own spools as CSV, for a spreadsheet.
#[utoipa::path(
    get,
    path = "/spools/export.csv",
    summary = "Your spools as CSV",
    responses((status = 200, description = "A CSV file, one row per spool.", body = String, content_type = "text/csv")),
)]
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

#[derive(serde::Serialize, utoipa::ToSchema)]
#[schema(as = SpoolsImported)]
struct Imported {
    created: usize,
}

/// Adds spools from a CSV file sent as the request body. All or nothing:
/// the rows are checked first and then added in one transaction, so a
/// problem in any row, whenever it shows, adds none and names the line.
#[utoipa::path(
    post,
    path = "/spools/import",
    summary = "Add spools from a CSV file",
    request_body(content = String, content_type = "text/csv", description = "The CSV file, as `export.csv` writes it. At most 10 MB."),
    responses((status = 201, body = Imported)),
)]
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
#[utoipa::path(
    get,
    path = "/spools",
    summary = "Your spools and the ones shared with you",
    params(SpoolFilter, SpoolPaging),
    responses((status = 200, body = [SpoolView])),
)]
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
#[utoipa::path(
    get,
    path = "/spools/summary",
    summary = "Counts over every spool the same filters match",
    params(SpoolFilter, SpoolPaging),
    responses((status = 200, body = SpoolSummary)),
)]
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

#[utoipa::path(
    get,
    path = "/spools/{id}",
    summary = "One spool",
    responses((status = 200, body = SpoolView)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(spools::get_spool(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    post,
    path = "/spools",
    summary = "Add a spool",
    responses((status = 201, body = SpoolView)),
)]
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

#[utoipa::path(
    put,
    path = "/spools/{id}",
    summary = "Change a spool",
    responses((status = 200, body = SpoolView)),
)]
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

#[utoipa::path(
    delete,
    path = "/spools/{id}",
    summary = "Delete a spool",
    responses((status = 204)),
)]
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

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = FavoriteSpool)]
struct FavoriteBody {
    favorite: bool,
}

/// `PUT /api/spools/{id}/favorite`: star a spool, or take its star off.
#[utoipa::path(
    put,
    path = "/spools/{id}/favorite",
    summary = "Star a spool, or take its star off",
    responses((status = 200, body = SpoolView)),
)]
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
#[utoipa::path(
    post,
    path = "/spools/{id}/move",
    summary = "Put a spool in a location",
    responses((status = 200, body = MovedSpools)),
)]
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
#[utoipa::path(
    post,
    path = "/spools/batch",
    summary = "Move, change the status of, star or delete several spools",
    responses((status = 200, body = BatchResult)),
)]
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
#[utoipa::path(
    delete,
    path = "/spools/{id}/printer-tag",
    summary = "Forget the printer RFID tag linked to a spool",
    responses((status = 200, body = SpoolView)),
)]
async fn unlink_printer_tag(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<SpoolView>> {
    spools::unlink_printer_tag(&s.pool, me.id, id).await?;
    Ok(Json(spools::get_spool(&s.pool, me.id, id).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = LinkSpoolTag)]
struct LinkTagBody {
    /// The tag's serial number in hex, with or without separators
    /// (`04:a2:3b:4c` and `04A23B4C` are the same tag).
    uid: String,
    /// Move the tag here when it's on another of the owner's spools.
    /// Without it, that is a 409.
    #[serde(default, rename = "move")]
    move_it: bool,
}

/// A spool a tag is on, named for the person.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct TaggedSpool {
    id: Uuid,
    /// Brand, product, color and label code: "Bambu Lab PLA Basic · Black (A12)".
    name: String,
}

/// The 409 of `POST /api/spools/{id}/tags`, for the API's description.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct TagElsewhereAnswer {
    error: crate::openapi::ApiErrorDetail,
    /// The spool the tag is on.
    spool: TaggedSpool,
}

/// `POST /api/spools/{id}/tags`: links an NFC tag to the spool by its
/// serial number, so scanning the tag finds the spool.
#[utoipa::path(
    post,
    path = "/spools/{id}/tags",
    summary = "Link an NFC tag to a spool by its serial number",
    responses(
        (status = 200, body = SpoolView),
        (status = 400, description = "`uid` isn't a serial number in hex.", body = crate::openapi::ApiError),
        (status = 403, description = "The tag is on a spool you can't change, which keeps it.", body = crate::openapi::ApiError),
        (status = 409, description = "The tag is on another of the owner's spools and `move` isn't true: code `tag_on_other_spool`, and that spool under `spool`.", body = TagElsewhereAnswer),
    ),
)]
async fn link_tag(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<LinkTagBody>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(
        spool_tags::link(&s.pool, me.id, id, &body.uid, body.move_it).await?,
    ))
}

/// `DELETE /api/spools/{id}/tags/{uid}`: takes an NFC tag off the spool.
#[utoipa::path(
    delete,
    path = "/spools/{id}/tags/{uid}",
    summary = "Take an NFC tag off a spool",
    responses(
        (status = 200, body = SpoolView),
        (status = 404, description = "The tag isn't on this spool.", body = crate::openapi::ApiError),
    ),
)]
async fn unlink_tag(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, uid)): Path<(Uuid, String)>,
) -> AppResult<Json<SpoolView>> {
    Ok(Json(spool_tags::unlink(&s.pool, me.id, id, &uid).await?))
}

/// `GET /api/spools/by-tag/{uid}`: the spool an NFC tag is on, by the
/// tag's serial number. Your own first, then one shared with you.
#[utoipa::path(
    get,
    path = "/spools/by-tag/{uid}",
    summary = "The spool an NFC tag is on",
    responses(
        (status = 200, body = SpoolView),
        (status = 400, description = "`uid` isn't a serial number in hex.", body = crate::openapi::ApiError),
        (status = 404, description = "No spool you can see has the tag.", body = crate::openapi::ApiError),
    ),
)]
async fn by_tag(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(uid): Path<String>,
) -> AppResult<Json<SpoolView>> {
    let uid = spool_tags::parse(&uid)?;
    let id = spool_tags::find(&s.pool, me.id, &uid)
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    Ok(Json(spools::get_spool(&s.pool, me.id, id).await?))
}

/// Your other entries of the same filament and spool size.
#[utoipa::path(
    get,
    path = "/spools/{id}/duplicates",
    summary = "Your other entries of the same filament and spool size",
    responses((status = 200, body = [SpoolView])),
)]
async fn duplicates(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<SpoolView>>> {
    Ok(Json(spools::duplicates(&s.pool, me.id, id).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = MergeSpools)]
struct MergeBody {
    spool_ids: Vec<Uuid>,
}

/// Folds `spool_ids` into this entry and deletes them.
#[utoipa::path(
    post,
    path = "/spools/{id}/merge",
    summary = "Fold other entries of the same filament into this one",
    responses((status = 200, body = SpoolView)),
)]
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

/// `PUT /api/spools/{id}/filament`: the body of `PUT /api/filaments/{id}`,
/// for this spool only. The spool gets a filament of its own with the
/// change, or joins one of yours that's the same once changed (brand,
/// material, product, color, diameter and finish); the other spools of
/// its filament keep it as it was. Returns the spool.
#[utoipa::path(
    put,
    path = "/spools/{id}/filament",
    summary = "Change the filament of this spool only",
    responses((status = 200, body = SpoolView)),
)]
async fn own_filament(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewFilament>,
) -> AppResult<Json<SpoolView>> {
    filaments::change_for_spool(&s.pool, me.id, id, body).await?;
    let spool = spools::get_spool(&s.pool, me.id, id).await?;
    activity::spool(
        &s.pool,
        Some(me.id),
        &spool,
        Action::Changed,
        Some("gave it a filament of its own".into()),
    )
    .await;
    Ok(Json(spool))
}

/// Takes one spool out of this entry into its own; returns the new entry.
#[utoipa::path(
    post,
    path = "/spools/{id}/split",
    summary = "Take one spool out of an entry into its own",
    responses((status = 201, body = SpoolView)),
)]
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

/// Where a spool taken out of a printer goes.
#[derive(Debug, Default, serde::Deserialize, utoipa::ToSchema)]
pub struct Shelve {
    /// A location of the spool's owner, such as a dry box. Left out, the
    /// spool goes back to the location it had, or the Shelf if that was a
    /// printer's.
    pub location_id: Option<Uuid>,
}

/// Takes a spool out of every printer slot it's in and puts it back where
/// it lives: the location given, else its own (such as its dry box), else
/// the Shelf. Filament only comes off a spool that's in a printer slot.
#[utoipa::path(
    post,
    path = "/spools/{id}/shelf",
    summary = "Take a spool out of its printer and put it on the shelf",
    request_body = Shelve,
    responses((status = 200, body = SpoolView)),
)]
async fn shelve(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    body: Option<Json<Shelve>>,
) -> AppResult<Json<SpoolView>> {
    let body = body.map(|b| b.0).unwrap_or_default();
    let spool = spools::shelve(&s.pool, me.id, id, body.location_id).await?;
    activity::spool(
        &s.pool,
        Some(me.id),
        &spool,
        Action::Moved,
        Some(match &spool.location_name {
            Some(n) => format!("took it out of its printer, to {n}"),
            None => "took it out of its printer".into(),
        }),
    )
    .await;
    Ok(Json(spool))
}

#[utoipa::path(
    post,
    path = "/spools/{id}/weight",
    summary = "Change a spool's weight: used some, weighed it, or a correction",
    responses((status = 200, body = WeightChange)),
)]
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

/// Marks a spool as seen where Rollcall says it is, as in a stocktake. A
/// weight is optional: the scale's reading is logged as a weigh-in, the net
/// grams left as a correction. Weighing a spool the usual way counts as a
/// check too.
#[utoipa::path(
    post,
    path = "/spools/{id}/checked",
    summary = "Mark a spool as seen, as in a stocktake",
    request_body(content = Option<spools::CheckSpool>, description = "Optional: what it weighs."),
    responses((status = 200, body = SpoolView)),
)]
async fn checked(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    body: axum::body::Bytes,
) -> AppResult<Json<SpoolView>> {
    // No body at all is a check without a weight.
    let body: spools::CheckSpool = if body.iter().all(u8::is_ascii_whitespace) {
        Default::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| AppError::BadRequest(format!("The request body isn't valid: {e}")))?
    };
    let (spool, event) = spools::check_spool(&s.pool, me.id, id, body).await?;
    if let Some(event) = event {
        let detail = activity::weight(&event);
        activity::spool(&s.pool, Some(me.id), &spool, Action::Weight, Some(detail)).await;
    }
    Ok(Json(spool))
}

/// `POST /api/spools/scale`: a scale's reading for the spool whose tag it read.
#[utoipa::path(
    post,
    path = "/spools/scale",
    summary = "A scale's reading for the spool whose tag it read",
    responses((status = 200, body = crate::repo::scale::ScaleResult)),
)]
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

#[derive(Deserialize, utoipa::IntoParams)]
struct HistoryQuery {
    limit: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/spools/{id}/weight-events",
    summary = "A spool's weight history",
    params(HistoryQuery),
    responses((status = 200, body = [WeightEvent])),
)]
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
