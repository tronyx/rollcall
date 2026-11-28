//! Adding a spool from a phone: a box's barcode, or a photo of its label.

use crate::{
    AppState,
    auth::CurrentUser,
    catalog::{BarcodeMatch, normalize_barcode},
    error::{AppError, AppResult},
    models::Filament,
    repo::barcodes,
    scraper::{ParseResult, llm::MAX_IMAGE_BYTES, parse_label_text},
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, header},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/scan", get(status))
        .route("/scan/barcode/{code}", get(barcode))
        .route(
            "/scan/photo",
            post(photo).layer(DefaultBodyLimit::max(MAX_IMAGE_BYTES)),
        )
        .route("/scan/text", post(text))
}

/// What this server can do with a scan.
#[derive(Serialize)]
struct Status {
    /// Barcodes are looked up in the filament catalog.
    catalog: bool,
    /// Barcodes the catalog doesn't know are looked up online.
    barcode_lookup: bool,
    /// Label photos are read by the AI step. Otherwise the browser reads
    /// the text itself and sends it to `/scan/text`.
    photos: bool,
}

async fn status(State(s): State<AppState>, _: CurrentUser) -> Json<Status> {
    Json(Status {
        catalog: s.catalog.enabled(),
        barcode_lookup: s.scraper.looks_up_barcodes(),
        photos: s.scraper.reads_photos(),
    })
}

/// What a barcode turned out to be. At most one of `filament`, `catalog`
/// and `lookup` is set, tried in that order.
#[derive(Serialize)]
struct BarcodeAnswer {
    /// The code as 8 or 13 digits.
    code: String,
    /// `saved`, `catalog`, `lookup`, or none when nothing knew it.
    found: Option<&'static str>,
    /// The filament this account saved the code as before.
    filament: Option<Filament>,
    /// The catalog color and size it belongs to.
    catalog: Option<BarcodeMatch>,
    /// What the online lookup knew, read like a product page.
    lookup: Option<ParseResult>,
    warnings: Vec<String>,
}

/// `GET /api/scan/barcode/{code}`: a UPC or EAN code, as saved before, from
/// the catalog, or from the online lookup.
async fn barcode(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(raw): Path<String>,
) -> AppResult<Json<BarcodeAnswer>> {
    let code = normalize_barcode(&raw)
        .ok_or_else(|| AppError::BadRequest("That isn't a UPC or EAN barcode number.".into()))?;
    let mut answer = BarcodeAnswer {
        code: code.clone(),
        found: None,
        filament: None,
        catalog: None,
        lookup: None,
        warnings: Vec::new(),
    };

    if let Some(f) = barcodes::saved(&s.pool, me.id, &code).await? {
        answer.found = Some("saved");
        answer.filament = Some(f);
        return Ok(Json(answer));
    }
    if s.catalog.enabled() {
        match s.catalog.barcode(&code).await {
            Ok(Some(m)) => {
                answer.found = Some("catalog");
                answer.catalog = Some(m);
                return Ok(Json(answer));
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!("filament catalog: {e:#}");
                answer
                    .warnings
                    .push("The filament catalog couldn't be reached.".into());
            }
        }
    }
    match s.scraper.lookup_barcode(&code).await {
        Ok(Some(r)) => {
            answer.found = Some("lookup");
            answer.lookup = Some(r);
        }
        Ok(None) => {}
        Err(e) => {
            tracing::warn!("barcode lookup for {code}: {e:#}");
            answer
                .warnings
                .push("The online barcode lookup couldn't be reached.".into());
        }
    }
    Ok(Json(answer))
}

/// `POST /api/scan/photo` with a JPEG, PNG, WebP or GIF as the body: what
/// the label in it says. Needs `ANTHROPIC_API_KEY`.
async fn photo(
    State(s): State<AppState>,
    _: CurrentUser,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<ParseResult>> {
    let media_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        media_type.as_str(),
        "image/jpeg" | "image/png" | "image/webp" | "image/gif"
    ) {
        return Err(AppError::BadRequest(
            "Send the photo as a JPEG, PNG, WebP or GIF.".into(),
        ));
    }
    if body.is_empty() {
        return Err(AppError::BadRequest("The photo is empty.".into()));
    }
    Ok(Json(s.scraper.parse_photo(&media_type, &body).await?))
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

/// `POST /api/scan/text` with `{"text"}`: what a label's text says, once the
/// browser has read it from a photo.
async fn text(_: CurrentUser, Json(body): Json<Text>) -> AppResult<Json<ParseResult>> {
    if body.text.chars().count() > 20_000 {
        return Err(AppError::BadRequest(
            "That's more text than a label has.".into(),
        ));
    }
    Ok(Json(parse_label_text(&body.text)))
}
