use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{HumidityReading, NewHumidityReading},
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
