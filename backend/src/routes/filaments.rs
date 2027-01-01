use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    catalog::{MakerPage, Named},
    error::{AppError, AppResult},
    models::{Filament, NewFilament},
    repo::{filaments, hueforge, lookups, prices, reorder},
    scraper::{ParseResult, label, order},
};
use axum::{
    Json,
    extract::{DefaultBodyLimit, Path, State},
    http::header,
    response::IntoResponse,
};
use serde::Deserialize;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Filaments",
        OpenApiRouter::default()
            .routes(routes!(list))
            .routes(routes!(hueforge_csv))
            .routes(routes!(show, update))
            .routes(routes!(maker_page))
            .routes(routes!(parse_url))
            .routes(routes!(read_label).layer(DefaultBodyLimit::max(label::MAX_BODY_BYTES)))
            .routes(routes!(set_reorder))
            .routes(routes!(price_history))
            .routes(routes!(reorder_list))
            .routes(routes!(parse_order)),
    )
}

#[derive(Deserialize, utoipa::ToSchema)]
struct OrderText {
    text: String,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
struct OrderItems {
    items: Vec<order::OrderItem>,
}

/// `POST /api/orders/parse`: the filament in a pasted order email, to check
/// and add as spools. Never saves anything.
#[utoipa::path(
    post,
    path = "/orders/parse",
    summary = "Find the filament in a pasted order email",
    responses((status = 200, body = OrderItems)),
)]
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

#[utoipa::path(
    get,
    path = "/filaments",
    summary = "Your filaments",
    responses((status = 200, body = [Filament])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Filament>>> {
    Ok(Json(filaments::list_filaments(&s.pool, me.id).await?))
}

#[utoipa::path(
    get,
    path = "/filaments/{id}",
    summary = "One filament",
    responses((status = 200, body = Filament)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Filament>> {
    Ok(Json(filaments::get_filament(&s.pool, me.id, id).await?))
}

#[derive(serde::Serialize, utoipa::ToSchema)]
struct MakerPageAnswer {
    /// Null when the maker's page for it isn't known.
    page: Option<MakerPage>,
}

/// Where the filament is on its maker's own site, for "Find it", from the
/// Rollcall Filament Database. Looked up in the copy this server keeps:
/// nothing about the filament is sent anywhere.
#[utoipa::path(
    get,
    path = "/filaments/{id}/maker-page",
    summary = "A filament's page on its maker's site",
    responses((status = 200, body = MakerPageAnswer)),
)]
async fn maker_page(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<MakerPageAnswer>> {
    let f = filaments::get_filament(&s.pool, me.id, id).await?;
    let page = s
        .catalog
        .maker_page(&Named {
            brand: &f.brand_name,
            material: &f.material_code,
            product: f.product_name.as_deref(),
            color: &f.color_name,
        })
        .await;
    Ok(Json(MakerPageAnswer { page }))
}

/// `PUT /api/filaments/{id}`: same body as an inline filament on a new spool.
#[utoipa::path(
    put,
    path = "/filaments/{id}",
    summary = "Change a filament",
    responses((status = 200, body = Filament)),
)]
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

#[derive(Deserialize, utoipa::ToSchema)]
struct ParseUrlRequest {
    url: String,
}

/// Fetches a product page and returns a pre-fill draft. Never saves anything.
#[utoipa::path(
    post,
    path = "/filaments/parse-url",
    summary = "Read a filament's details from a product page",
    responses((status = 200, body = ParseResult)),
)]
async fn parse_url(
    State(s): State<AppState>,
    Json(body): Json<ParseUrlRequest>,
) -> AppResult<Json<ParseResult>> {
    let materials = lookups::material_codes(&s.pool).await?;
    Ok(Json(s.scraper.parse(&body.url, &materials).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = ReadLabel)]
struct ReadLabelRequest {
    /// Up to three photos: the spool's label, its box or bag. The page
    /// shrinks them first; each can be up to 5 MB.
    photos: Vec<label::Photo>,
}

/// Reads a filament's details from photos of its label or box, for the Add
/// spool form. The server reads the text on the photos itself. If an AI
/// step is set up, it fills what the text left out, from the text, or reads
/// the photos when the text isn't enough. Fields read from the text are
/// marked `ocr`, those from the AI step `llm`. Never saves anything, and the
/// photos are not kept.
#[utoipa::path(
    post,
    path = "/filaments/read-label",
    summary = "Read a filament's details from photos of its label",
    responses(
        (status = 200, body = ParseResult),
        (status = 400, description = "A photo couldn't be opened as a picture, or is too big.", body = crate::openapi::ApiError),
        (status = 503, description = "The files for reading text couldn't be had and there's no AI step, or the AI step couldn't read the photos.", body = crate::openapi::ApiError),
    ),
)]
async fn read_label(
    State(s): State<AppState>,
    Json(body): Json<ReadLabelRequest>,
) -> AppResult<Json<ParseResult>> {
    let materials = lookups::material_codes(&s.pool).await?;
    let brands = s.catalog.brands().await;
    Ok(Json(
        s.scraper
            .read_label(body.photos, &materials, &brands)
            .await?,
    ))
}

/// `GET /api/filaments/{id}/prices`: what you paid for a filament before,
/// from your own spools of it priced over 0, empty and archived ones too,
/// leaving out gifts. Each purchase (an entry, with any spools taken out of
/// it since) gives a kilo's price: what was paid over the kilos bought.
/// Newest first, dated by the purchase date or, without one, the day the
/// spool was added. Per currency, never
/// converted: the lowest, the average (all paid over all kilos) and the
/// latest. Spools shared with you from other accounts never count.
#[utoipa::path(
    get,
    path = "/filaments/{id}/prices",
    summary = "What you paid for a filament before",
    responses(
        (status = 200, body = prices::FilamentPrices),
        (status = 404, description = "No filament you can see has this id.", body = crate::openapi::ApiError),
    ),
)]
async fn price_history(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<prices::FilamentPrices>> {
    Ok(Json(prices::for_filament(&s.pool, me.id, id).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = SetReorder)]
struct ReorderBody {
    /// Keep at least this many spools; null turns the alert off.
    reorder_below: Option<i32>,
}

/// `PUT /api/filaments/{id}/reorder`: how many spools of it to keep.
#[utoipa::path(
    put,
    path = "/filaments/{id}/reorder",
    summary = "Say how many spools of a filament to keep",
    responses((status = 200, body = Filament)),
)]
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
#[utoipa::path(
    get,
    path = "/reorder",
    summary = "Your filaments with fewer spools left than you keep",
    responses((status = 200, body = [reorder::Reorder])),
)]
async fn reorder_list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<reorder::Reorder>>> {
    Ok(Json(reorder::list(&s.pool, me.id).await?))
}

/// `GET /api/filaments/hueforge.csv`: your filaments with a color and a TD,
/// in HueForge's filament library layout. `X-Skipped` says how many were
/// left out.
#[utoipa::path(
    get,
    path = "/filaments/hueforge.csv",
    summary = "Your filaments as a HueForge filament library",
    responses((status = 200, description = "CSV. `X-Skipped` says how many filaments without a color or a TD were left out.", body = String, content_type = "text/csv")),
)]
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
