use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{NewQueueEntry, QueueEntry, QueueOrder, UpdateQueueEntry},
    repo::queue,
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
        "Print queue",
        OpenApiRouter::default()
            .routes(routes!(list, add))
            .routes(routes!(reorder))
            .routes(routes!(update, remove)),
    )
}

/// Your queue, top first, with the copies done and what's left takes.
#[utoipa::path(
    get,
    path = "/queue",
    summary = "The print queue, with copies done and whether your spools cover the rest",
    responses((status = 200, body = [QueueEntry])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<QueueEntry>>> {
    Ok(Json(
        queue::list(&s.pool, &s.uploads, &s.library, me.id).await?,
    ))
}

/// Adds a model at the bottom of the queue.
#[utoipa::path(
    post,
    path = "/queue",
    summary = "Add a model to the bottom of the print queue",
    responses((status = 201, body = QueueEntry)),
)]
async fn add(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewQueueEntry>,
) -> AppResult<(StatusCode, Json<QueueEntry>)> {
    let id = queue::add(&s.pool, &s.uploads, &s.library, me.id, &body).await?;
    let entry = queue::get(&s.pool, &s.uploads, &s.library, me.id, id).await?;
    Ok((StatusCode::CREATED, Json(entry)))
}

/// Changes an entry's plate, copies, printer, note or copies done by hand.
#[utoipa::path(
    put,
    path = "/queue/{id}",
    summary = "Change a print queue entry",
    responses((status = 200, body = QueueEntry)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateQueueEntry>,
) -> AppResult<Json<QueueEntry>> {
    queue::update(&s.pool, me.id, id, &body).await?;
    Ok(Json(
        queue::get(&s.pool, &s.uploads, &s.library, me.id, id).await?,
    ))
}

/// Takes an entry off the queue. Its prints stay.
#[utoipa::path(
    delete,
    path = "/queue/{id}",
    summary = "Take an entry off the print queue",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    queue::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Puts the queue in a new order: every entry's id, top first.
#[utoipa::path(
    put,
    path = "/queue/order",
    summary = "Reorder the print queue",
    responses((status = 200, body = [QueueEntry])),
)]
async fn reorder(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<QueueOrder>,
) -> AppResult<Json<Vec<QueueEntry>>> {
    queue::reorder(&s.pool, me.id, &body.ids).await?;
    Ok(Json(
        queue::list(&s.pool, &s.uploads, &s.library, me.id).await?,
    ))
}
