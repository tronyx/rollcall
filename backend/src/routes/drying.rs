use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::SpoolView,
    repo::{
        activity,
        drying::{self, DryingSession, SpoolDrying, StartDrying},
    },
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

// Under `/spools`, so pages and jobs that follow spool changes hear of
// these too: a session starting or ending changes its spool's status.
pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Drying",
        OpenApiRouter::default()
            .routes(routes!(running, start))
            .routes(routes!(end))
            .routes(routes!(remove))
            .routes(routes!(for_spool)),
    )
}

/// Notes each spool's change of status in the activity feed.
async fn record(s: &AppState, me: Uuid, changed: &[(SpoolView, SpoolView)]) {
    for (before, after) in changed {
        if let Some((action, detail)) = activity::changes(before, after) {
            activity::spool(&s.pool, Some(me), after, action, Some(detail)).await;
        }
    }
}

/// `GET /api/spools/drying`: your spools that are drying now.
#[utoipa::path(
    get,
    path = "/spools/drying",
    summary = "Your spools that are drying now",
    responses((status = 200, body = [DryingSession])),
)]
async fn running(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<DryingSession>>> {
    Ok(Json(drying::running(&s.pool, me.id).await?))
}

/// `POST /api/spools/drying`: start drying one or more spools.
#[utoipa::path(
    post,
    path = "/spools/drying",
    summary = "Start drying one or more spools",
    request_body = StartDrying,
    responses((status = 201, body = [DryingSession])),
)]
async fn start(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<StartDrying>,
) -> AppResult<(StatusCode, Json<Vec<DryingSession>>)> {
    let (sessions, changed) = drying::start(&s.pool, me.id, body).await?;
    record(&s, me.id, &changed).await;
    Ok((StatusCode::CREATED, Json(sessions)))
}

/// `POST /api/spools/drying/{id}/end`: take the spool out now.
#[utoipa::path(
    post,
    path = "/spools/drying/{id}/end",
    summary = "Take a spool out of the dryer now",
    responses((status = 200, body = DryingSession)),
)]
async fn end(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<DryingSession>> {
    let (session, changed) = drying::end(&s.pool, me.id, id).await?;
    record(&s, me.id, changed.as_slice()).await;
    Ok(Json(session))
}

/// `DELETE /api/spools/drying/{id}`: take a finished session out of the history.
#[utoipa::path(
    delete,
    path = "/spools/drying/{id}",
    summary = "Take a finished drying session out of the history",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    drying::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/spools/{id}/drying`: a spool's drying history, and what its
/// filament says about drying it.
#[utoipa::path(
    get,
    path = "/spools/{id}/drying",
    summary = "A spool's drying history, and what its filament says about drying it",
    responses((status = 200, body = SpoolDrying)),
)]
async fn for_spool(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<SpoolDrying>> {
    Ok(Json(drying::for_spool(&s.pool, me.id, id).await?))
}
