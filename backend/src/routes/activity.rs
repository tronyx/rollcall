use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::activity::{self, Activity},
};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new().route("/activity", get(list))
}

#[derive(Deserialize)]
struct ActivityQuery {
    /// An entry's id: return the ones before it.
    before: Option<Uuid>,
    /// Only this spool's entries.
    spool_id: Option<Uuid>,
    limit: Option<i64>,
}

/// `GET /api/activity`: who changed what, newest first.
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<ActivityQuery>,
) -> AppResult<Json<Vec<Activity>>> {
    Ok(Json(
        activity::list(&s.pool, me.id, f.before, f.spool_id, f.limit.unwrap_or(50)).await?,
    ))
}
