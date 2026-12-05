use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{NewProject, PlanFilament, PlannedFilament, Project},
    repo::projects,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::get,
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects", get(list).post(create))
        .route("/projects/{id}", get(show).put(update).delete(remove))
        .route("/projects/{id}/filaments", get(planned).put(set_planned))
}

/// What the project plans to use, against what's in stock.
async fn planned(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<PlannedFilament>>> {
    Ok(Json(projects::planned(&s.pool, me.id, id).await?))
}

/// Replaces the project's planned filaments.
async fn set_planned(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Vec<PlanFilament>>,
) -> AppResult<Json<Vec<PlannedFilament>>> {
    Ok(Json(
        projects::set_planned(&s.pool, me.id, id, &body).await?,
    ))
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Project>>> {
    Ok(Json(projects::list(&s.pool, me.id).await?))
}

async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Project>> {
    Ok(Json(projects::get(&s.pool, me.id, id).await?))
}

async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewProject>,
) -> AppResult<(StatusCode, Json<Project>)> {
    Ok((
        StatusCode::CREATED,
        Json(projects::create(&s.pool, me.id, &body).await?),
    ))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewProject>,
) -> AppResult<Json<Project>> {
    Ok(Json(projects::update(&s.pool, me.id, id, &body).await?))
}

async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    projects::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
