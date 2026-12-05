use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{Filament, NewFilament},
    repo::{filaments, hueforge, lookups, reorder},
    scraper::{ParseResult, order},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::header,
    response::IntoResponse,
    routing::{get, post, put},
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/filaments", get(list))
        .route("/filaments/hueforge.csv", get(hueforge_csv))
        .route("/filaments/{id}", get(show).put(update))
        .route("/filaments/parse-url", post(parse_url))
        .route("/filaments/{id}/reorder", put(set_reorder))
        .route("/reorder", get(reorder_list))
        .route("/orders/parse", post(parse_order))
}

#[derive(Deserialize)]
struct OrderText {
    text: String,
}

#[derive(serde::Serialize)]
struct OrderItems {
    items: Vec<order::OrderItem>,
}

/// `POST /api/orders/parse`: the filament in a pasted order email, to check
/// and add as spools. Never saves anything.
async fn parse_order(
    CurrentUser(_me): CurrentUser,
    Json(body): Json<OrderText>,
) -> AppResult<Json<OrderItems>> {
    if body.text.len() > order::MAX_TEXT {
        return Err(AppError::BadRequest(
            "that's too long for an order; paste only the email's text".into(),
        ));
    }
    Ok(Json(OrderItems {
        items: order::parse(&body.text),
    }))
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Filament>>> {
    Ok(Json(filaments::list_filaments(&s.pool, me.id).await?))
}

async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Filament>> {
    Ok(Json(filaments::get_filament(&s.pool, me.id, id).await?))
}

/// `PUT /api/filaments/{id}`: same body as an inline filament on a new spool.
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewFilament>,
) -> AppResult<Json<Filament>> {
    Ok(Json(
        filaments::update_filament(&s.pool, me.id, id, body).await?,
    ))
}

#[derive(Deserialize)]
struct ParseUrlRequest {
    url: String,
}

/// Fetches a product page and returns a pre-fill draft. Never saves anything.
async fn parse_url(
    State(s): State<AppState>,
    Json(body): Json<ParseUrlRequest>,
) -> AppResult<Json<ParseResult>> {
    let materials = lookups::material_codes(&s.pool).await?;
    Ok(Json(s.scraper.parse(&body.url, &materials).await?))
}

#[derive(Deserialize)]
struct ReorderBody {
    /// Keep at least this many spools; null turns the alert off.
    reorder_below: Option<i32>,
}

/// `PUT /api/filaments/{id}/reorder`: how many spools of it to keep.
async fn set_reorder(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ReorderBody>,
) -> AppResult<Json<Filament>> {
    reorder::set(&s.pool, me.id, id, body.reorder_below).await?;
    Ok(Json(filaments::get_filament(&s.pool, me.id, id).await?))
}

/// `GET /api/reorder`: your filaments with fewer spools left than you keep.
async fn reorder_list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<reorder::Reorder>>> {
    Ok(Json(reorder::list(&s.pool, me.id).await?))
}

/// `GET /api/filaments/hueforge.csv`: your filaments with a color and a TD,
/// in HueForge's filament library layout. `X-Skipped` says how many were
/// left out.
async fn hueforge_csv(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<impl IntoResponse> {
    let (csv, skipped) = hueforge::export(&s.pool, me.id).await?;
    let name = format!(
        "rollcall-hueforge-{}.csv",
        chrono::Utc::now().format("%Y-%m-%d")
    );
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (
                header::HeaderName::from_static("x-skipped"),
                skipped.to_string(),
            ),
        ],
        csv,
    ))
}
