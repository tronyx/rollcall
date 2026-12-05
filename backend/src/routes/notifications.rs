use crate::{
    AppState,
    auth::{Admin, CurrentUser},
    error::{AppError, AppResult},
    repo::notifications::{self, Channel, Integrations, SaveChannel, SaveIntegrations},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/notifications/channels", get(list).post(create))
        .route("/notifications/channels/{id}", put(update).delete(remove))
        .route("/notifications/channels/{id}/test", post(test))
        .route(
            "/admin/integrations",
            get(integrations).put(save_integrations),
        )
}

async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Channel>>> {
    Ok(Json(notifications::list(&s.pool, me.id).await?))
}

async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveChannel>,
) -> AppResult<(StatusCode, Json<Channel>)> {
    super::check_target(&s, &me, body.url.as_deref()).await?;
    Ok((
        StatusCode::CREATED,
        Json(notifications::create(&s.pool, me.id, body).await?),
    ))
}

async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveChannel>,
) -> AppResult<Json<Channel>> {
    super::check_target(&s, &me, body.url.as_deref()).await?;
    Ok(Json(notifications::update(&s.pool, me.id, id, body).await?))
}

async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    notifications::delete(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/notifications/channels/{id}/test`: sends a test message.
/// 503 with the reason when it doesn't arrive.
async fn test(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Channel>> {
    let c = notifications::get(&s.pool, me.id, id).await?;
    s.notify
        .test(&c)
        .await
        .map_err(|e| AppError::Unavailable(format!("The test didn't go through: {e}.")))?;
    Ok(Json(notifications::get(&s.pool, me.id, id).await?))
}

async fn integrations(State(s): State<AppState>, Admin(_): Admin) -> AppResult<Json<Integrations>> {
    let row = notifications::server(&s.pool).await?;
    Ok(Json(notifications::integrations(
        row,
        s.notify.mqtt_status(),
    )))
}

async fn save_integrations(
    State(s): State<AppState>,
    Admin(_): Admin,
    Json(body): Json<SaveIntegrations>,
) -> AppResult<Json<Integrations>> {
    let row = notifications::save_server(&s.pool, body).await?;
    s.notify.reload_mqtt();
    let status = if row.mqtt_enabled {
        "connecting".to_string()
    } else {
        "off".to_string()
    };
    Ok(Json(notifications::integrations(row, status)))
}
