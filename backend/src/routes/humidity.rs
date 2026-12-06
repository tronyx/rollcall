use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{HumidityReading, LocationHumidity, NewHumidityReading},
    repo::humidity,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Humidity",
        OpenApiRouter::default()
            .routes(routes!(list, add))
            .routes(routes!(by_location))
            .routes(routes!(list_for_location, add_for_location))
            .routes(routes!(remove)),
    )
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
struct ListQuery {
    /// How many to return: 200 unless given, at most 1000.
    limit: Option<i64>,
    /// The `X-Next-Cursor` of the page before.
    cursor: Option<String>,
}

/// `GET /api/spools/{id}/humidity`: newest first, a page at a time.
#[utoipa::path(
    get,
    path = "/spools/{id}/humidity",
    summary = "A spool's humidity readings, newest first",
    params(ListQuery),
    responses((status = 200, body = [HumidityReading])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Query(page): Query<ListQuery>,
) -> AppResult<Response> {
    let page = humidity::list(&s.pool, me.id, id, page.limit, page.cursor.as_deref()).await?;
    Ok(super::paged::paged(page))
}

#[utoipa::path(
    post,
    path = "/spools/{id}/humidity",
    summary = "Add a humidity reading for a spool",
    request_body = NewHumidityReading,
    responses((status = 201, body = HumidityReading)),
)]
async fn add(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewHumidityReading>,
) -> AppResult<(StatusCode, Json<HumidityReading>)> {
    Ok((
        StatusCode::CREATED,
        Json(humidity::add(&s.pool, me.id, id, body).await?),
    ))
}

#[utoipa::path(
    delete,
    path = "/humidity/{id}",
    summary = "Delete a humidity reading",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    humidity::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/locations/humidity`: the newest reading and the trend of each
/// location that has one.
#[utoipa::path(
    get,
    path = "/locations/humidity",
    summary = "The newest reading and the trend of each location that has one",
    responses((status = 200, body = [LocationHumidity])),
)]
async fn by_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<LocationHumidity>>> {
    Ok(Json(humidity::by_location(&s.pool, me.id).await?))
}

/// `GET /api/locations/{id}/humidity`: a location's readings, newest first.
#[utoipa::path(
    get,
    path = "/locations/{id}/humidity",
    summary = "A location's humidity readings, newest first",
    responses((status = 200, body = [HumidityReading])),
)]
async fn list_for_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<HumidityReading>>> {
    Ok(Json(humidity::list_for_location(&s.pool, me.id, id).await?))
}

/// `POST /api/locations/{id}/humidity`: a reading for a location, which
/// goes for the spools kept there.
#[utoipa::path(
    post,
    path = "/locations/{id}/humidity",
    summary = "Add a humidity reading for a location",
    request_body = NewHumidityReading,
    responses((status = 201, body = HumidityReading)),
)]
async fn add_for_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewHumidityReading>,
) -> AppResult<(StatusCode, Json<HumidityReading>)> {
    Ok((
        StatusCode::CREATED,
        Json(humidity::add_for_location(&s.pool, me.id, id, body).await?),
    ))
}
