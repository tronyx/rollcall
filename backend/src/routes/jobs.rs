//! Background jobs: the list, one job, and asking one to stop. A job is
//! its account's; an admin sees and stops anyone's.

use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    error::{AppError, AppResult},
    jobs,
    repo::jobs::{self as repo, Job},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/jobs", get(list))
        .route("/jobs/{id}", get(one))
        .route("/jobs/{id}/cancel", post(cancel))
}

#[derive(Debug, Default, Deserialize)]
struct ListQuery {
    /// For an admin: every account's jobs, not only their own.
    #[serde(default)]
    all: bool,
    /// Only this kind.
    kind: Option<String>,
}

/// `GET /api/jobs`: your newest jobs, running or not, newest first.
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
