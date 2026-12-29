use super::orders::InShop;
use crate::openapi::area;
use crate::{
    AppState,
    error::AppResult,
    models::{NewProduct, Product, StockPieces},
    repo::orders,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Products",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(show, update, remove))
            .routes(routes!(archive))
            .routes(routes!(unarchive))
            .routes(routes!(set_stock)),
    )
}

#[utoipa::path(
    get,
    path = "/products",
    summary = "The shop's products by name, archived ones too",
    responses((status = 200, body = [Product])),
)]
async fn list(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<Product>>> {
    Ok(Json(orders::products(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/products",
    summary = "Add a product, with one to 100 options",
    responses((status = 201, body = Product), (status = 409, description = "Another product has one of its SKUs")),
)]
async fn create(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewProduct>,
) -> AppResult<(StatusCode, Json<Product>)> {
    let me = shop.writer()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::save_product(&s.pool, me, None, &body).await?),
    ))
}

#[utoipa::path(
    get,
    path = "/products/{id}",
    summary = "One product",
    responses((status = 200, body = Product)),
)]
async fn show(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Product>> {
    Ok(Json(orders::product(&s.pool, shop.id(), id).await?))
}

#[utoipa::path(
    put,
    path = "/products/{id}",
    summary = "Change a product and its options",
    responses((status = 200, body = Product), (status = 409, description = "It changed since `version`, or another product has one of its SKUs")),
)]
async fn update(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewProduct>,
) -> AppResult<Json<Product>> {
    let me = shop.writer()?;
    Ok(Json(
        orders::save_product(&s.pool, me, Some(id), &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/products/{id}",
    summary = "Delete a product no order has; archive one that was sold",
    responses((status = 204), (status = 409, description = "An order has it")),
)]
async fn remove(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::delete_product(&s.pool, shop.writer()?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/products/{id}/archive",
    summary = "Archive a product, so new orders don't offer it",
    responses((status = 200, body = Product)),
)]
async fn archive(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Product>> {
    Ok(Json(
        orders::set_product_archived(&s.pool, shop.writer()?, id, true).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/products/{id}/unarchive",
    summary = "Bring back an archived product",
    responses((status = 200, body = Product)),
)]
async fn unarchive(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Product>> {
    Ok(Json(
        orders::set_product_archived(&s.pool, shop.writer()?, id, false).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/products/{id}/options/{option_id}/stock",
    summary = "Set how many of an option are in stock",
    description = "Pieces added this way have no print, so an order that takes them has no cost \
                   for them.",
    responses((status = 200, body = Product)),
)]
async fn set_stock(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, option_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<StockPieces>,
) -> AppResult<Json<Product>> {
    Ok(Json(
        orders::set_stock(&s.pool, shop.writer()?, id, option_id, body.pieces).await?,
    ))
}
