use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{HumidityReading, LocationHumidity, NewHumidityReading},
    repo::humidity,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
    routing::{delete, get},
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/spools/{id}/humidity", get(list).post(add))
        .route("/locations/humidity", get(by_location))
        .route(
            "/locations/{id}/humidity",
            get(list_for_location).post(add_for_location),
        )
        .route("/humidity/{id}", delete(remove))
}

#[derive(serde::Deserialize)]
struct ListQuery {
    /// How many to return: 200 unless given, at most 1000.
    limit: Option<i64>,
    /// The `X-Next-Cursor` of the page before.
    cursor: Option<String>,
}

/// `GET /api/spools/{id}/humidity`: newest first, a page at a time.
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Query(page): Query<ListQuery>,
) -> AppResult<Response> {
    let page = humidity::list(&s.pool, me.id, id, page.limit, page.cursor.as_deref()).await?;
    Ok(super::paged::paged(page))
}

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
async fn by_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<LocationHumidity>>> {
    Ok(Json(humidity::by_location(&s.pool, me.id).await?))
}

/// `GET /api/locations/{id}/humidity`: a location's readings, newest first.
async fn list_for_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<HumidityReading>>> {
    Ok(Json(humidity::list_for_location(&s.pool, me.id, id).await?))
}

/// `POST /api/locations/{id}/humidity`: a reading for a location, which
/// goes for the spools kept there.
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
