//! The model library: `/api/models` and `/api/model-files`.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{Admin, CurrentUser},
    error::{AppError, AppResult},
    model_files,
    models::{
        DuplicateFiles, LibraryModel, LibraryModelDetail, LibraryScan, ModelBatch, ModelFacets,
        ModelFilter, OpenLink, SaveModel, UploadConflict, sniff_image,
    },
    repo::{
        library::{self, NewFile},
        storage,
    },
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::AsyncWriteExt;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

/// The most one upload may hold, all files together.
pub const MAX_UPLOAD_BYTES: usize = 4 * 1024 * 1024 * 1024;
/// A ZIP is weighed by what comes out of it, but the archive itself stops at
/// this many times the room left (and never below [`ZIP_FLOOR`]): enough for
/// one padded with files that aren't models, without writing gigabytes to
/// disk for an account with little room.
const ZIP_ROOM_FACTOR: u64 = 2;
const ZIP_FLOOR: u64 = 100 * 1024 * 1024;
/// A thumbnail is a small picture.
const MAX_THUMBNAIL_BYTES: usize = 8 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Models",
        OpenApiRouter::default()
            .routes(routes!(list, upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)))
            .routes(routes!(facets))
            .routes(routes!(duplicates))
            .routes(routes!(scan))
            .routes(routes!(batch))
            .routes(routes!(show, update, remove))
            .routes(routes!(add_files).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)))
            .routes(
                routes!(thumbnail, set_thumbnail, clear_thumbnail)
                    .layer(DefaultBodyLimit::max(MAX_THUMBNAIL_BYTES)),
            )
            .routes(routes!(download_all))
            .routes(routes!(remove_file))
            .routes(routes!(file))
            .routes(routes!(plate_picture))
            .routes(routes!(open_link))
            .routes(routes!(set_print_model)),
    )
}

/// Links a slicer opens: the token is the sign-in, for a few minutes.
pub fn public_routes() -> OpenApiRouter<AppState> {
    area("Models", OpenApiRouter::default().routes(routes!(opened)))
}

/// `POST /api/model-files/{id}/open-link`.
#[utoipa::path(
    post,
    path = "/model-files/{id}/open-link",
    summary = "Make a short-lived link a slicer can open a model file with",
    responses((status = 200, body = OpenLink)),
)]
async fn open_link(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<OpenLink>> {
    Ok(Json(library::open_link(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    get,
    path = "/open/{token}/{name}",
    summary = "A model file, by a link from `open-link`",
    description = "The token in the address is the sign-in, for a few minutes.",
    responses((status = 200, description = "The file.", body = crate::openapi::File, content_type = "application/octet-stream")),
)]
async fn opened(
    State(s): State<AppState>,
    Path((token, _name)): Path<(String, String)>,
) -> AppResult<Response> {
    let (f, name) = library::opened(&s.pool, &token).await?;
    let path =
        library::file_path(&s.uploads, &s.library, &f, &name).ok_or(AppError::NotFound("file"))?;
    stream(&path, content_type(&f.format), Some(&f.original_name)).await
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = SetPrintModel)]
struct PrintModel {
    model_id: Option<Uuid>,
}

/// `PUT /api/prints/{id}/model`: which model a print was, or `null`.
#[utoipa::path(
    put,
    path = "/prints/{id}/model",
    summary = "Say which model a print was",
    responses((status = 200, body = crate::models::Print)),
)]
async fn set_print_model(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<PrintModel>,
) -> AppResult<Json<crate::models::Print>> {
    library::set_print_model(&s.pool, me.id, id, body.model_id).await?;
    Ok(Json(crate::repo::prints::get(&s.pool, me.id, id).await?))
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::BadRequest(msg.into())
}

#[derive(Deserialize, utoipa::IntoParams)]
struct ListPage {
    /// How many to return, at most 5000. Left out: all, up to that many.
    limit: Option<i64>,
    /// The `X-Next-Cursor` of the page before.
    cursor: Option<String>,
}

/// `GET /api/models`: the answer is the array it always was. With `limit`
/// it is one page of it; `X-Next-Cursor` says there is more, and
/// `X-Total-Count` how many match in all.
#[utoipa::path(
    get,
    path = "/models",
    summary = "Your model library",
    params(ModelFilter, ListPage),
    responses((status = 200, body = [LibraryModel])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<ModelFilter>,
    Query(at): Query<ListPage>,
) -> AppResult<Response> {
    let page = library::page(&s.pool, me.id, &f, at.limit, at.cursor.as_deref()).await?;
    Ok(super::paged::paged(page))
}

#[utoipa::path(
    get,
    path = "/models/{id}",
    summary = "One model, with its files and prints",
    responses((status = 200, body = LibraryModelDetail)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<LibraryModelDetail>> {
    Ok(Json(detail(&s, me.id, id).await?))
}

/// A model with what its sliced 3MFs take.
async fn detail(s: &AppState, me: Uuid, id: Uuid) -> AppResult<LibraryModelDetail> {
    // Its 3MFs not read yet (just added, say), before they're shown.
    library::fill_print_settings(&s.pool, &s.uploads, &s.library, Some(id)).await?;
    // Its files not measured yet (just added, say), before they're shown.
    library::fill_sizes(&s.pool, &s.uploads, &s.library, Some(id)).await?;
    let d = library::get(&s.pool, me, id).await?;
    library::with_plates(&s.pool, &s.uploads, &s.library, d).await
}

#[utoipa::path(
    put,
    path = "/models/{id}",
    summary = "Change a model",
    responses((status = 200, body = LibraryModel)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveModel>,
) -> AppResult<Json<LibraryModel>> {
    Ok(Json(library::update(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/models/{id}",
    summary = "Delete a model and its files",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    library::delete(&s.pool, me.id, &s.uploads, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/models/facets",
    summary = "The tags, file kinds and sources in your library, for filters",
    responses((status = 200, body = ModelFacets)),
)]
async fn facets(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<ModelFacets>> {
    Ok(Json(library::facets(&s.pool, me.id).await?))
}

#[utoipa::path(
    get,
    path = "/models/duplicates",
    summary = "Files that are in your library more than once",
    responses((status = 200, body = [DuplicateFiles])),
)]
async fn duplicates(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<DuplicateFiles>>> {
    Ok(Json(library::duplicates(&s.pool, me.id).await?))
}

/// Reads the library folder into the admin's library, as a background
/// job: the answer is the job (`202 Accepted`), whose `result` is the
/// [`LibraryScan`] once it's done. A folder that isn't there is refused
/// at once.
#[utoipa::path(
    post,
    path = "/models/scan",
    summary = "Read the library folder into your library",
    responses((status = 202, body = crate::repo::jobs::Job)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn scan(
    State(s): State<AppState>,
    Admin(me): Admin,
) -> AppResult<(StatusCode, Json<crate::repo::jobs::Job>)> {
    library::library_folder(&s.library).await?;
    let (pool, uploads, root) = (s.pool.clone(), s.uploads.clone(), s.library.clone());
    let job = crate::jobs::start(
        &s.pool,
        &s.events,
        me.id,
        crate::jobs::LIBRARY_SCAN,
        &["models"],
        move |progress| async move {
            let found: LibraryScan =
                library::scan(&pool, me.id, &uploads, &root, &progress).await?;
            library::fill_print_settings(&pool, &uploads, &root, None).await?;
            library::fill_sizes(&pool, &uploads, &root, None).await?;
            Ok(serde_json::to_value(found).map_err(anyhow::Error::from)?)
        },
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = ModelBatchDone)]
struct BatchDone {
    changed: usize,
}

#[utoipa::path(
    post,
    path = "/models/batch",
    summary = "Tag, move or delete several models",
    responses((status = 200, body = BatchDone)),
)]
async fn batch(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<ModelBatch>,
) -> AppResult<Json<BatchDone>> {
    Ok(Json(BatchDone {
        changed: library::batch(&s.pool, me.id, &s.uploads, &body).await?,
    }))
}

/// Files saved from one upload, removed again if the upload fails.
#[derive(Default)]
struct Saved {
    dir: PathBuf,
    files: Vec<NewFile>,
    picture: Option<Vec<u8>>,
    /// The first file's name, for the model's name.
    first_name: Option<String>,
    /// The bytes the account may still upload, when the admin set a limit.
    room: Option<u64>,
}

impl Saved {
    /// The bytes of the files kept so far.
    fn kept(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Whether `more` bytes on top of the files kept still fit.
    fn fits(&self, more: u64) -> AppResult<()> {
        storage::fits(self.room, self.kept().saturating_add(more), true)
    }

    /// Whether a ZIP of `size` bytes is still worth unpacking.
    fn zip_fits(&self, size: u64) -> AppResult<()> {
        match self.room {
            Some(room) => {
                let left = room.saturating_sub(self.kept());
                let most = left.saturating_mul(ZIP_ROOM_FACTOR).max(ZIP_FLOOR);
                storage::fits(Some(most), size, true)
            }
            None => Ok(()),
        }
    }

    async fn discard(&self) {
        for f in &self.files {
            let _ = tokio::fs::remove_file(self.dir.join(&f.file_name)).await;
        }
    }
}

/// Streams one file field to disk, then keeps its model files: a model
/// file as is, a ZIP unpacked.
async fn save_field(
    field: &mut axum::extract::multipart::Field<'_>,
    saved: &mut Saved,
) -> AppResult<()> {
    let original = field
        .file_name()
        .map(str::to_string)
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| bad("each file needs a name"))?;
    let format = model_files::format_of(&original);
    let zip = model_files::is_zip(&original);
    if format.is_none() && !zip {
        return Err(bad(format!(
            "{} isn't an STL, 3MF, OBJ, STEP or ZIP file",
            model_files::base_name(&original)
        )));
    }
    let id = Uuid::now_v7();
    let partial = saved.dir.join(format!(".{id}.part"));
    let mut out = tokio::fs::File::create(&partial)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let written: AppResult<()> = async {
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|e| bad(format!("could not read the upload: {e}")))?
        {
            size += chunk.len() as u64;
            // A ZIP is weighed by what comes out of it, once it's unpacked;
            // the archive only has to stay within reach of that.
            if zip {
                saved.zip_fits(size)?;
            } else {
                saved.fits(size)?;
            }
            hasher.update(&chunk);
            out.write_all(&chunk)
                .await
                .map_err(|e| AppError::Internal(e.into()))?;
        }
        out.flush()
            .await
            .map_err(|e| AppError::Internal(e.into()))?;
        Ok(())
    }
    .await;
    drop(out);
    let result: AppResult<()> = async {
        match written {
            Err(e) => Err(e),
            Ok(()) if size == 0 => Err(bad(format!(
                "{} is empty",
                model_files::base_name(&original)
            ))),
            Ok(()) if zip => {
                let (p, d) = (partial.clone(), saved.dir.clone());
                // Weighed while it unpacks, so a ZIP too big for the room
                // left stops there instead of filling the disk first.
                let room = saved.room.map(|r| r.saturating_sub(saved.kept()));
                let unpacked =
                    tokio::task::spawn_blocking(move || model_files::unpack_zip(&p, &d, room))
                        .await
                        .map_err(anyhow::Error::from)?
                        .map_err(|e| {
                            if e.is::<model_files::NoRoom>() {
                                storage::full(true)
                            } else {
                                bad(format!("{}: {e:#}", model_files::base_name(&original)))
                            }
                        })?;
                if unpacked.files.is_empty() {
                    Err(bad(format!(
                        "{} has no STL, 3MF, OBJ or STEP files in it",
                        model_files::base_name(&original)
                    )))
                } else {
                    saved
                        .files
                        .extend(unpacked.files.into_iter().map(|u| NewFile {
                            source: "upload",
                            file_name: u.file_name,
                            original_name: u.original_name,
                            format: u.format,
                            size: u.size,
                            sha256: u.sha256,
                        }));
                    if saved.picture.is_none() {
                        saved.picture = unpacked.image;
                    }
                    Ok(())
                }
            }
            Ok(()) => {
                let format = format.unwrap_or("stl");
                let p = partial.clone();
                let is_zip = tokio::task::spawn_blocking(move || model_files::looks_like_zip(&p))
                    .await
                    .unwrap_or(false);
                if format == "3mf" && !is_zip {
                    Err(bad(format!(
                        "{} isn't a 3MF file",
                        model_files::base_name(&original)
                    )))
                } else {
                    let file_name = format!("{id}.{format}");
                    tokio::fs::rename(&partial, saved.dir.join(&file_name))
                        .await
                        .map_err(|e| AppError::Internal(e.into()))?;
                    saved.files.push(NewFile {
                        source: "upload",
                        file_name,
                        original_name: model_files::base_name(&original).to_string(),
                        format,
                        size,
                        sha256: model_files::hex(&hasher.finalize()),
                    });
                    Ok(())
                }
            }
        }
    }
    .await;
    let _ = tokio::fs::remove_file(&partial).await;
    if saved.first_name.is_none() {
        saved.first_name = Some(original);
    }
    result
}

/// The form `POST /api/models` and `POST /api/models/{id}/files` take, for
/// the API's description: the handlers read the fields as they arrive.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct ModelUpload {
    /// One or more files: STL, 3MF, OBJ, STEP, or a ZIP of them.
    #[schema(value_type = Vec<String>, format = Binary)]
    file: Vec<Vec<u8>>,
    /// The new model's name. Left out, it comes from the first file.
    name: Option<String>,
    /// What to do when you already have it: `keep` both (the default),
    /// `ask` (a 409 that says what it repeats) or `replace`.
    duplicates: Option<String>,
    /// With `duplicates=replace`, the id of the model whose files these replace.
    replace: Option<Uuid>,
}

/// The 409 of `POST /api/models` with `duplicates=ask`, for the API's
/// description.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct UploadConflictAnswer {
    error: crate::openapi::ApiErrorDetail,
    duplicate: UploadConflict,
}

/// An upload's text fields.
#[derive(Default)]
struct Fields {
    name: Option<String>,
    /// `ask`, `replace` or `keep` (the default).
    duplicates: Option<String>,
    /// With `duplicates=replace`, the model whose files these replace.
    replace: Option<String>,
}

/// Takes in the rest of an upload without keeping any of it. A browser
/// that is still sending when the answer comes shows a failed connection
/// instead of the answer, and "you're out of storage" is worth reading.
async fn drain(form: &mut Multipart) {
    while let Ok(Some(mut field)) = form.next_field().await {
        while let Ok(Some(_)) = field.chunk().await {}
    }
}

/// Reads an upload's files and its text fields.
///
/// `room` is how many bytes the account may still upload, if the admin set a
/// limit: an upload that needs more stops as soon as that shows.
async fn read_upload(
    dir: PathBuf,
    room: Option<u64>,
    mut form: Multipart,
) -> AppResult<(Saved, Fields)> {
    if room == Some(0) {
        drain(&mut form).await;
        return Err(storage::full(true));
    }
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let mut saved = Saved {
        dir,
        room,
        ..Default::default()
    };
    let mut fields = Fields::default();
    let result: AppResult<()> = async {
        while let Some(mut field) = form
            .next_field()
            .await
            .map_err(|e| bad(format!("could not read the upload: {e}")))?
        {
            let key = field.name().unwrap_or_default().to_string();
            match key.as_str() {
                "file" | "files" => {
                    save_field(&mut field, &mut saved).await?;
                    saved.fits(0)?;
                }
                "name" | "duplicates" | "replace" => {
                    let v = Some(field.text().await.map_err(|e| bad(e.to_string()))?);
                    match key.as_str() {
                        "name" => fields.name = v,
                        "duplicates" => fields.duplicates = v,
                        _ => fields.replace = v,
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        saved.discard().await;
        if matches!(e, AppError::TooLarge(_)) {
            drain(&mut form).await;
        }
        return Err(e);
    }
    if saved.files.is_empty() {
        return Err(bad("no files were uploaded"));
    }
    Ok((saved, fields))
}

/// The picture for new files: one from a ZIP, or the one inside a 3MF.
async fn picture(s: &AppState, saved: &Saved) -> Option<String> {
    match &saved.picture {
        Some(bytes) => library::save_picture(&s.uploads, bytes).await,
        None => library::first_thumbnail(&s.uploads, &s.library, &saved.files).await,
    }
}

/// `POST /api/models` as `multipart/form-data`: one or more `file` fields
/// (STL, 3MF, OBJ, STEP, or a ZIP of them) and an optional `name`. They
/// become one new model.
///
/// `duplicates` says what to do when you already have a model with a file
/// of the same contents or the same name: `keep` (the default) adds the new
/// one anyway, `ask` answers `409` with the models it repeats and a free
/// name, and `replace` (with `replace` set to a model's id) puts the new
/// files in place of that model's files instead.
#[utoipa::path(
    post,
    path = "/models",
    summary = "Add a model from uploaded files",
    request_body(content = inline(ModelUpload), content_type = "multipart/form-data", description = "One or more `file` fields (STL, 3MF, OBJ, STEP, or a ZIP of them) and an optional `name`. At most 4 GB in all."),
    responses(
        (status = 201, description = "The new model.", body = LibraryModelDetail),
        (status = 200, description = "With `duplicates=replace`: the model whose files were replaced.", body = LibraryModelDetail),
        (status = 409, description = "With `duplicates=ask`, when you already have it: the error, and what it repeats under `duplicate`.", body = UploadConflictAnswer),
    ),
)]
async fn upload(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    form: Multipart,
) -> AppResult<Response> {
    let room = storage::room(&s.pool, me.id).await?;
    let (saved, fields) = read_upload(library::dir(&s.uploads), room, form).await?;
    let name = fields
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| model_files::model_name(saved.first_name.as_deref().unwrap_or("")));
    let mode = fields.duplicates.as_deref().unwrap_or("keep");
    let replace = match mode {
        "keep" | "ask" => None,
        "replace" => match fields.replace.as_deref().map(|v| v.trim().parse::<Uuid>()) {
            Some(Ok(id)) => Some(id),
            _ => {
                saved.discard().await;
                return Err(bad(
                    "duplicates=replace needs the id of the model to replace",
                ));
            }
        },
        other => {
            saved.discard().await;
            return Err(bad(format!(
                "duplicates must be ask, replace or keep, not {other}"
            )));
        }
    };
    if mode == "ask" {
        let hashes: Vec<&str> = saved.files.iter().map(|f| f.sha256.as_str()).collect();
        let found = library::upload_duplicates(&s.pool, me.id, &name, &hashes).await;
        match found {
            Ok(d) if d.is_empty() => {}
            Ok(duplicates) => {
                saved.discard().await;
                let suggested_name = library::free_name(&s.pool, me.id, &name).await?;
                let message = match duplicates.as_slice() {
                    [one] if one.same_file => {
                        format!("You already have this file in {}.", one.name)
                    }
                    [one] => format!("You already have a model named {}.", one.name),
                    many => format!("This repeats {} of your models.", many.len()),
                };
                let body = serde_json::json!({
                    "error": { "code": "duplicate", "message": message },
                    "duplicate": UploadConflict { name, suggested_name, duplicates },
                });
                return Ok((StatusCode::CONFLICT, Json(body)).into_response());
            }
            Err(e) => {
                saved.discard().await;
                return Err(e);
            }
        }
    }
    let thumb = picture(&s, &saved).await;
    let done = match replace {
        Some(id) => {
            library::replace_files(&s.pool, me.id, &s.uploads, id, &saved.files, thumb.clone())
                .await
                .map(|()| (id, StatusCode::OK))
        }
        None => library::create(&s.pool, me.id, &name, &saved.files, thumb.clone(), None)
            .await
            .map(|id| (id, StatusCode::CREATED)),
    };
    match done {
        Ok((id, status)) => Ok((status, Json(detail(&s, me.id, id).await?)).into_response()),
        Err(e) => {
            saved.discard().await;
            if let Some(t) = thumb {
                let _ = tokio::fs::remove_file(library::dir(&s.uploads).join(t)).await;
            }
            Err(e)
        }
    }
}

/// `POST /api/models/{id}/files`: more files for a model.
#[utoipa::path(
    post,
    path = "/models/{id}/files",
    summary = "Add files to a model",
    request_body(content = inline(ModelUpload), content_type = "multipart/form-data", description = "One or more `file` fields. At most 4 GB in all."),
    responses((status = 200, body = LibraryModelDetail)),
)]
async fn add_files(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    form: Multipart,
) -> AppResult<Json<LibraryModelDetail>> {
    // Not found before reading a large upload.
    library::summary(&s.pool, me.id, id).await?;
    let room = storage::room(&s.pool, me.id).await?;
    let (saved, _) = read_upload(library::dir(&s.uploads), room, form).await?;
    let thumb = picture(&s, &saved).await;
    if let Err(e) = library::add_files(&s.pool, me.id, &s.uploads, id, &saved.files, thumb).await {
        saved.discard().await;
        return Err(e);
    }
    Ok(Json(detail(&s, me.id, id).await?))
}

#[utoipa::path(
    get,
    path = "/models/{id}/thumbnail",
    summary = "A model's picture",
    responses((status = 200, description = "The picture.", body = crate::openapi::File, content_type = "image/*")),
)]
async fn thumbnail(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let name = library::thumbnail(&s.pool, me.id, id)
        .await?
        .ok_or(AppError::NotFound("thumbnail"))?;
    let bytes = tokio::fs::read(library::dir(&s.uploads).join(&name))
        .await
        .map_err(|_| AppError::NotFound("thumbnail"))?;
    let (content_type, _) = sniff_image(&bytes).ok_or(AppError::NotFound("thumbnail"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CACHE_CONTROL,
            "private, max-age=31536000, immutable",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .body(Body::from(bytes))
        .map_err(|e| AppError::Internal(e.into()))
}

/// `PUT /api/models/{id}/thumbnail` with the picture as the body: one the
/// browser drew from the 3D view, or one of your own.
#[utoipa::path(
    put,
    path = "/models/{id}/thumbnail",
    summary = "Set a model's picture",
    request_body(content = crate::openapi::File, content_type = "image/*", description = "A PNG, JPEG or WebP picture. At most 8 MB."),
    responses((status = 200, body = LibraryModel)),
)]
async fn set_thumbnail(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> AppResult<Json<LibraryModel>> {
    let (_, ext) =
        sniff_image(&body).ok_or_else(|| bad("that isn't a JPEG, PNG, WebP, GIF or AVIF image"))?;
    Ok(Json(
        library::set_thumbnail(&s.pool, me.id, &s.uploads, id, &body, ext).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/models/{id}/thumbnail",
    summary = "Remove a model's picture",
    responses((status = 204)),
)]
async fn clear_thumbnail(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    library::clear_thumbnail(&s.pool, me.id, &s.uploads, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A file name that's safe inside a quoted header value.
fn header_name(name: &str) -> String {
    let base = model_files::base_name(name);
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " .-_()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.trim().is_empty() {
        "model".into()
    } else {
        clean
    }
}

fn content_type(format: &str) -> &'static str {
    match format {
        "stl" => "model/stl",
        "3mf" => "model/3mf",
        "obj" => "model/obj",
        "step" | "stp" => "model/step",
        _ => "application/octet-stream",
    }
}

#[derive(Deserialize, utoipa::IntoParams)]
struct FileQuery {
    #[serde(default)]
    download: bool,
}

async fn stream(path: &FsPath, content_type: &str, name: Option<&str>) -> AppResult<Response> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| AppError::NotFound("file"))?;
    let len = file
        .metadata()
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .len();
    let mut r = Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, len)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .header(header::CACHE_CONTROL, "private, no-cache");
    if let Some(n) = name {
        r = r.header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", header_name(n)),
        );
    }
    r.body(Body::from_stream(tokio_util::io::ReaderStream::new(file)))
        .map_err(|e| AppError::Internal(e.into()))
}

/// One file, for the 3D view or (with `?download=true`) to save.
#[utoipa::path(
    get,
    path = "/model-files/{id}/file",
    summary = "One model file",
    params(FileQuery),
    responses((status = 200, description = "The file, for the 3D view or (with `download=true`) to save.", body = crate::openapi::File, content_type = "application/octet-stream")),
)]
async fn file(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Query(fq): Query<FileQuery>,
) -> AppResult<Response> {
    let (f, name) = library::file(&s.pool, me.id, id).await?;
    let path =
        library::file_path(&s.uploads, &s.library, &f, &name).ok_or(AppError::NotFound("file"))?;
    stream(
        &path,
        content_type(&f.format),
        fq.download.then_some(f.original_name.as_str()),
    )
    .await
}

/// The picture a slicer saved of one plate of a 3MF.
#[utoipa::path(
    get,
    path = "/model-files/{id}/plates/{plate}/picture",
    summary = "The picture of one plate of a 3MF",
    params(("id" = Uuid, Path, description = "The model file."), ("plate" = u32, Path, description = "The plate number, from 1.")),
    responses((status = 200, description = "The picture.", body = crate::openapi::File, content_type = "image/*")),
)]
async fn plate_picture(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, plate)): Path<(Uuid, u32)>,
) -> AppResult<Response> {
    let (f, name) = library::file(&s.pool, me.id, id).await?;
    if f.format != "3mf" {
        return Err(AppError::NotFound("picture"));
    }
    let path =
        library::file_path(&s.uploads, &s.library, &f, &name).ok_or(AppError::NotFound("file"))?;
    let bytes =
        tokio::task::spawn_blocking(move || model_files::threemf_plate_picture(&path, plate))
            .await
            .ok()
            .flatten()
            .ok_or(AppError::NotFound("picture"))?;
    let (content_type, _) = sniff_image(&bytes).ok_or(AppError::NotFound("picture"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        // The file can change in the library folder, so not for long.
        .header(header::CACHE_CONTROL, "private, max-age=300")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .body(Body::from(bytes))
        .map_err(|e| AppError::Internal(e.into()))
}

#[utoipa::path(
    delete,
    path = "/model-files/{id}",
    summary = "Delete one file of a model",
    responses((status = 204)),
)]
async fn remove_file(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    library::delete_file(&s.pool, me.id, &s.uploads, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// All of a model's files in one ZIP.
#[utoipa::path(
    get,
    path = "/models/{id}/download",
    summary = "All of a model's files in one ZIP",
    responses((status = 200, description = "A ZIP file.", body = crate::openapi::File, content_type = "application/zip")),
)]
async fn download_all(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let (name, files) = library::files_of(&s.pool, me.id, &s.uploads, &s.library, id).await?;
    if files.is_empty() {
        return Err(bad("this model has no files"));
    }
    let dir = library::dir(&s.uploads);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let tmp = dir.join(format!(".{}.download", Uuid::now_v7()));
    let entries: Vec<(String, String, Option<PathBuf>)> = files
        .into_iter()
        .map(|(f, p)| (f.original_name, f.format, p))
        .collect();
    let path = tmp.clone();
    let written = tokio::task::spawn_blocking(move || write_zip(&path, &entries))
        .await
        .map_err(anyhow::Error::from)?;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(AppError::Internal(e));
    }
    let file = tokio::fs::File::open(&tmp)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let len = file
        .metadata()
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .len();
    // The open file stays readable after its name is gone.
    let _ = tokio::fs::remove_file(&tmp).await;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}.zip\"", header_name(&name)),
            ),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}

fn write_zip(path: &FsPath, entries: &[(String, String, Option<PathBuf>)]) -> anyhow::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let mut used = std::collections::HashSet::new();
    for (original, format, path) in entries {
        let Some(path) = path else { continue };
        let Ok(mut f) = std::fs::File::open(path) else {
            tracing::warn!("download: skipping missing file {}", path.display());
            continue;
        };
        // Paths from a ZIP keep their folders; never one that climbs out.
        let clean: Vec<&str> = original
            .split(['/', '\\'])
            .filter(|p| !p.is_empty() && *p != "." && *p != "..")
            .collect();
        let base = if clean.is_empty() {
            format!("model.{format}")
        } else {
            clean.join("/")
        };
        let mut entry = base.clone();
        let mut n = 1;
        while !used.insert(entry.clone()) {
            n += 1;
            entry = match base.rsplit_once('.') {
                Some((stem, ext)) => format!("{stem} ({n}).{ext}"),
                None => format!("{base} ({n})"),
            };
        }
        // A 3MF is compressed already.
        let method = if format == "3mf" {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .large_file(true);
        zip.start_file(entry, options)?;
        std::io::copy(&mut f, &mut zip)?;
    }
    use std::io::Write;
    zip.finish()?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn with(room: Option<u64>, kept: u64) -> Saved {
        Saved {
            room,
            files: vec![NewFile {
                source: "upload",
                file_name: "a.stl".into(),
                original_name: "a.stl".into(),
                format: "stl",
                size: kept,
                sha256: String::new(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_zip_stops_at_twice_the_room_left() {
        // 300 MB left: the archive may reach 600 MB.
        let saved = with(Some(1000 * MB), 700 * MB);
        assert!(saved.zip_fits(600 * MB).is_ok());
        assert!(saved.zip_fits(600 * MB + 1).is_err());
        // Little room left still allows a small archive.
        let saved = with(Some(1000 * MB), 990 * MB);
        assert!(saved.zip_fits(ZIP_FLOOR).is_ok());
        assert!(saved.zip_fits(ZIP_FLOOR + 1).is_err());
        // No limit, no check.
        assert!(with(None, 0).zip_fits(u64::MAX).is_ok());
    }
}
