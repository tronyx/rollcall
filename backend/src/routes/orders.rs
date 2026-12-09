use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{
        Customer, LinkOrderPrint, NewCustomer, NewOrder, Order, OrderFilter, OrderSettings,
        SetOrderStatus,
    },
    repo::orders,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Orders",
        OpenApiRouter::default()
            .routes(routes!(get_settings, put_settings))
            .routes(routes!(list, create))
            .routes(routes!(show, update, remove))
            .routes(routes!(set_status))
            .routes(routes!(link_print))
            .routes(routes!(unlink_print))
            .routes(routes!(customers, create_customer))
            .routes(routes!(customer, update_customer, remove_customer)),
    )
}

#[utoipa::path(
    get,
    path = "/orders/settings",
    summary = "Whether Orders is turned on for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn get_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<OrderSettings>> {
    Ok(Json(orders::settings(&s.pool, me.id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/settings",
    summary = "Turn Orders on or off for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn put_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<OrderSettings>,
) -> AppResult<Json<OrderSettings>> {
    Ok(Json(orders::set_settings(&s.pool, me.id, &body).await?))
}

#[utoipa::path(
    get,
    path = "/orders",
    summary = "Your orders, newest first",
    params(OrderFilter),
    responses((status = 200, body = [Order])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<OrderFilter>,
) -> AppResult<Json<Vec<Order>>> {
    Ok(Json(orders::list(&s.pool, me.id, &f).await?))
}

#[utoipa::path(
    post,
    path = "/orders",
    summary = "Add an order",
    responses((status = 201, body = Order)),
)]
async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewOrder>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::create(&s.pool, me.id, &body).await?),
    ))
}

#[utoipa::path(
    get,
    path = "/orders/{id}",
    summary = "One order, with its history",
    responses((status = 200, body = Order)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::get(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/{id}",
    summary = "Change an order and its items",
    responses((status = 200, body = Order)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewOrder>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::update(&s.pool, me.id, id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}",
    summary = "Delete an order",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/{id}/status",
    summary = "Move an order to another status, with a note",
    responses((status = 200, body = Order)),
)]
async fn set_status(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SetOrderStatus>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_status(&s.pool, me.id, id, body.status, body.note.as_deref()).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/items/{item_id}/prints",
    summary = "Count a print toward an order's item",
    responses((status = 200, body = Order)),
)]
async fn link_print(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LinkOrderPrint>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::link_print(&s.pool, me.id, id, item_id, &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}/items/{item_id}/prints/{print_id}",
    summary = "Stop counting a print toward an order's item",
    responses((status = 200, body = Order)),
)]
async fn unlink_print(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, item_id, print_id)): Path<(Uuid, Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::unlink_print(&s.pool, me.id, id, item_id, print_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/customers",
    summary = "Your customers",
    responses((status = 200, body = [Customer])),
)]
async fn customers(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Customer>>> {
    Ok(Json(orders::customers(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/customers",
    summary = "Add a customer",
    responses((status = 201, body = Customer)),
)]
async fn create_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewCustomer>,
) -> AppResult<(StatusCode, Json<Customer>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::create_customer(&s.pool, me.id, &body).await?),
    ))
}

#[utoipa::path(
    get,
    path = "/customers/{id}",
    summary = "One customer",
    responses((status = 200, body = Customer)),
)]
async fn customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    Ok(Json(orders::customer(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/customers/{id}",
    summary = "Change a customer",
    responses((status = 200, body = Customer)),
)]
async fn update_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewCustomer>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::update_customer(&s.pool, me.id, id, &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/customers/{id}",
    summary = "Delete a customer; their orders stay",
    responses((status = 204)),
)]
async fn remove_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::delete_customer(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
