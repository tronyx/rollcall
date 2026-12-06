use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{NewProject, PlanFilament, PlannedFilament, Project},
    repo::projects,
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
        "Projects",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(show, update, remove))
            .routes(routes!(planned, set_planned)),
    )
}

/// What the project plans to use, against what's in stock.
#[utoipa::path(
    get,
    path = "/projects/{id}/filaments",
    summary = "What a project plans to use, against what is in stock",
    responses((status = 200, body = [PlannedFilament])),
)]
async fn planned(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<PlannedFilament>>> {
    Ok(Json(projects::planned(&s.pool, me.id, id).await?))
}

/// Replaces the project's planned filaments.
#[utoipa::path(
    put,
    path = "/projects/{id}/filaments",
    summary = "Replace a project's planned filaments",
    request_body = [PlanFilament],
    responses((status = 200, body = [PlannedFilament])),
)]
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

#[utoipa::path(
    get,
    path = "/projects",
    summary = "Your projects",
    responses((status = 200, body = [Project])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Project>>> {
    Ok(Json(projects::list(&s.pool, me.id).await?))
}

#[utoipa::path(
    get,
    path = "/projects/{id}",
    summary = "One project",
    responses((status = 200, body = Project)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Project>> {
    Ok(Json(projects::get(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    post,
    path = "/projects",
    summary = "Add a project",
    request_body = NewProject,
    responses((status = 201, body = Project)),
)]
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

#[utoipa::path(
    put,
    path = "/projects/{id}",
    summary = "Change a project",
    request_body = NewProject,
    responses((status = 200, body = Project)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewProject>,
) -> AppResult<Json<Project>> {
    Ok(Json(projects::update(&s.pool, me.id, id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/projects/{id}",
    summary = "Delete a project",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    projects::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
