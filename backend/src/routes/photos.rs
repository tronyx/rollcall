use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{Photo, PhotoOwner, sniff_image},
    repo::photos,
};
use axum::{
    Json,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{StatusCode, header},
    response::Response,
};
use serde::Deserialize;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

/// The largest photo accepted. Phone photos are usually 2-8 MB.
pub const MAX_PHOTO_BYTES: usize = 20 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Photos",
        OpenApiRouter::default()
            .routes(
                routes!(list, upload)
                    // Room for the form fields around the file.
                    .layer(DefaultBodyLimit::max(MAX_PHOTO_BYTES + 64 * 1024)),
            )
            .routes(routes!(from_url))
            .routes(routes!(show, caption, remove))
            .routes(routes!(file)),
    )
}

#[utoipa::path(
    get,
    path = "/photos",
    summary = "The photos of a spool, a filament, a piece of equipment, a print, a printer or a dryer",
    params(PhotoOwner),
    responses((status = 200, body = [Photo])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(owner): Query<PhotoOwner>,
) -> AppResult<Json<Vec<Photo>>> {
    Ok(Json(photos::list(&s.pool, me.id, &owner).await?))
}

#[utoipa::path(
    get,
    path = "/photos/{id}",
    summary = "One photo",
    responses((status = 200, body = Photo)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Photo>> {
    Ok(Json(photos::get(&s.pool, me.id, id).await?.0))
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::BadRequest(msg.into())
}

/// The form `POST /api/photos` takes, for the API's description: the
/// handler reads the fields as they arrive.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct PhotoUpload {
    /// The picture: JPEG, PNG, WebP, GIF or AVIF, at most 20 MB.
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    spool_id: Option<Uuid>,
    filament_id: Option<Uuid>,
    equipment_id: Option<Uuid>,
    print_id: Option<Uuid>,
    /// A printer's picture: it replaces the one the printer had.
    printer_id: Option<Uuid>,
    /// A dryer's picture: it replaces the one the dryer had.
    dryer_id: Option<Uuid>,
    caption: Option<String>,
}

/// `POST /api/photos` as `multipart/form-data`: one of `spool_id`,
/// `filament_id`, `equipment_id`, `print_id`, `printer_id` or `dryer_id`, a
/// `file`, and an optional `caption`. A printer or dryer has one picture: a
/// new one replaces the old.
#[utoipa::path(
    post,
    path = "/photos",
    summary = "Add a photo",
    request_body(content = inline(PhotoUpload), content_type = "multipart/form-data", description = "One of `spool_id`, `filament_id`, `equipment_id`, `print_id`, `printer_id` or `dryer_id`, a `file` (JPEG, PNG, WebP, GIF or AVIF, at most 20 MB) and an optional `caption`. A printer or dryer has one picture: a new one replaces the old, row and file."),
    responses((status = 201, body = Photo)),
)]
async fn upload(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    mut form: Multipart,
) -> AppResult<(StatusCode, Json<Photo>)> {
    let mut owner = PhotoOwner::default();
    let mut caption = None;
    let mut file: Option<(Vec<u8>, Option<String>)> = None;
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|e| bad(format!("could not read the upload: {e}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        let id =
            |v: String| Uuid::parse_str(v.trim()).map_err(|_| bad(format!("{name} must be an id")));
        match name.as_str() {
            "file" => {
                let original = field.file_name().map(str::to_string);
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| bad(format!("could not read the file: {e}")))?;
                file = Some((bytes.to_vec(), original));
            }
            "spool_id" | "filament_id" | "equipment_id" | "print_id" | "printer_id"
            | "dryer_id" => {
                let value = field.text().await.map_err(|e| bad(e.to_string()))?;
                let parsed = Some(id(value)?);
                match name.as_str() {
                    "spool_id" => owner.spool_id = parsed,
                    "filament_id" => owner.filament_id = parsed,
                    "print_id" => owner.print_id = parsed,
                    "printer_id" => owner.printer_id = parsed,
                    "dryer_id" => owner.dryer_id = parsed,
                    _ => owner.equipment_id = parsed,
                }
            }
            "caption" => caption = Some(field.text().await.map_err(|e| bad(e.to_string()))?),
            _ => {}
        }
    }
    let (bytes, original) = file.ok_or_else(|| bad("no file was uploaded"))?;
    let (content_type, ext) = checked_image(&bytes)?;
    let photo = photos::add(
        &s.pool,
        me.id,
        &s.uploads,
        &owner,
        &bytes,
        content_type,
        ext,
        original,
        caption,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(photo)))
}

/// A photo's type and file extension, from its bytes: it must be a JPEG,
/// PNG, WebP, GIF or AVIF image of at most 20 MB.
fn checked_image(bytes: &[u8]) -> AppResult<(&'static str, &'static str)> {
    if bytes.is_empty() {
        return Err(bad("the file is empty"));
    }
    if bytes.len() > MAX_PHOTO_BYTES {
        return Err(bad("photos can be up to 20 MB"));
    }
    sniff_image(bytes).ok_or_else(|| bad("that isn't a JPEG, PNG, WebP, GIF or AVIF image"))
}

/// `POST /api/photos/from-url`: a printer's or dryer's picture from a link.
#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = PhotoFromUrl)]
struct FromUrl {
    /// A link to a picture, or to a product page with one (`og:image`,
    /// `twitter:image` or schema.org `Product.image`).
    url: String,
    /// Give this or `dryer_id`.
    printer_id: Option<Uuid>,
    /// Give this or `printer_id`.
    dryer_id: Option<Uuid>,
}

/// The picture is fetched once with the link parser's fetcher and its
/// address rules, checked by its bytes like an upload, and stored as it
/// is. It replaces the printer's or dryer's picture; on any error the old
/// one stays.
#[utoipa::path(
    post,
    path = "/photos/from-url",
    summary = "Give a printer or dryer a picture from a link",
    description = "`url` is a picture (JPEG, PNG, WebP, GIF or AVIF, at most 20 MB) or a product page: the page's `og:image`, `twitter:image` or schema.org `Product.image` is fetched. Give one of `printer_id` or `dryer_id`. The link follows the link parser's address rules (http or https, no private addresses unless the server allows them). The picture is fetched once and kept; it replaces the old one, row and file. A link that isn't allowed, a blocked page, a page with no picture, or a picture of another type or over 20 MB is a 400 with a plain message, and the old picture stays.",
    responses((status = 201, body = Photo)),
)]
async fn from_url(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<FromUrl>,
) -> AppResult<(StatusCode, Json<Photo>)> {
    let owner = PhotoOwner {
        printer_id: body.printer_id,
        dryer_id: body.dryer_id,
        ..Default::default()
    };
    // Yours, before anything is fetched.
    photos::check_machine(&s.pool, me.id, &owner).await?;
    let picture = s.scraper.fetch_picture(&body.url, MAX_PHOTO_BYTES).await?;
    let (content_type, ext) = checked_image(&picture.bytes)?;
    let photo = photos::replace_machine_photo(
        &s.pool,
        me.id,
        &s.uploads,
        &owner,
        &picture.bytes,
        content_type,
        ext,
        picture.original_name,
        None,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(photo)))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = PhotoCaption)]
struct CaptionBody {
    caption: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/photos/{id}",
    summary = "Change a photo's caption",
    responses((status = 200, body = Photo)),
)]
async fn caption(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<CaptionBody>,
) -> AppResult<Json<Photo>> {
    Ok(Json(
        photos::set_caption(&s.pool, me.id, id, body.caption).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/photos/{id}",
    summary = "Delete a photo",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    photos::delete(&s.pool, me.id, &s.uploads, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The image itself. A photo's file never changes, so browsers may cache it for good.
#[utoipa::path(
    get,
    path = "/photos/{id}/file",
    summary = "The picture itself",
    responses((status = 200, description = "The image. It never changes, so it may be cached for good.", body = crate::openapi::File, content_type = "image/*")),
)]
async fn file(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let (photo, file_name) = photos::get(&s.pool, me.id, id).await?;
    let bytes = tokio::fs::read(s.uploads.join(&file_name))
        .await
        .map_err(|_| AppError::NotFound("photo file"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, photo.content_type)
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
