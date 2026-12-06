//! Background jobs: the list, one job, and asking one to stop. A job is
//! its account's; an admin sees and stops anyone's.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    error::{AppError, AppResult},
    jobs,
    repo::jobs::{self as repo, Job},
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Jobs",
        OpenApiRouter::default()
            .routes(routes!(list))
            .routes(routes!(one))
            .routes(routes!(cancel)),
    )
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
struct ListQuery {
    /// For an admin: every account's jobs, not only their own.
    #[serde(default)]
    all: bool,
    /// Only this kind.
    kind: Option<String>,
}

/// `GET /api/jobs`: your newest jobs, running or not, newest first.
#[utoipa::path(
    get,
    path = "/jobs",
    summary = "Your newest background jobs",
    params(ListQuery),
    responses((status = 200, body = [Job])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Query(query): Query<ListQuery>,
) -> AppResult<Json<Vec<Job>>> {
    let owner = if query.all && rights.is_admin() {
        None
    } else {
        Some(me.id)
    };
    Ok(Json(
        repo::list(&s.pool, owner, query.kind.as_deref()).await?,
    ))
}

/// The job, for its account or an admin; for anyone else there is none.
async fn find(s: &AppState, me: Uuid, rights: Rights, id: Uuid) -> AppResult<Job> {
    repo::get(&s.pool, id)
        .await?
        .filter(|j| j.owner_id == me || rights.is_admin())
        .ok_or(AppError::NotFound("job"))
}

#[utoipa::path(
    get,
    path = "/jobs/{id}",
    summary = "One background job",
    responses((status = 200, body = Job)),
)]
async fn one(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Job>> {
    Ok(Json(find(&s, me.id, rights, id).await?))
}

/// `POST /api/jobs/{id}/cancel`: asks a running job to stop where that is
/// safe. The answer is the job as it is now; it ends as `cancelled` a
/// moment later. A job that already ended is answered as it ended.
#[utoipa::path(
    post,
    path = "/jobs/{id}/cancel",
    summary = "Ask a running job to stop",
    responses((status = 200, body = Job)),
)]
async fn cancel(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Job>> {
    let job = find(&s, me.id, rights, id).await?;
    if job.state == "running" {
        jobs::cancel(id);
    }
    Ok(Json(job))
}
