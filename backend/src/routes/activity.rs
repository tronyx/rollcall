use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::activity::{self, Activity},
};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area("Activity", OpenApiRouter::default().routes(routes!(list)))
}

#[derive(Deserialize, utoipa::IntoParams)]
struct ActivityQuery {
    /// An entry's id: return the ones before it.
    before: Option<Uuid>,
    /// Only this spool's entries.
    spool_id: Option<Uuid>,
    limit: Option<i64>,
}

/// `GET /api/activity`: who changed what, newest first.
#[utoipa::path(
    get,
    path = "/activity",
    summary = "Who changed what, newest first",
    params(ActivityQuery),
    responses((status = 200, body = [Activity])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<ActivityQuery>,
) -> AppResult<Json<Vec<Activity>>> {
    Ok(Json(
        activity::list(&s.pool, me.id, f.before, f.spool_id, f.limit.unwrap_or(50)).await?,
    ))
}
