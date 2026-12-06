use crate::{
    AppState,
    auth::{Admin, CurrentUser},
    error::{AppError, AppResult},
    repo::{
        mqtt_inputs::{self, MqttInput, SaveMqttInput},
        notifications::{self, Channel, Integrations, SaveChannel, SaveIntegrations},
    },
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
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
        .route("/mqtt-inputs", get(inputs).post(add_input))
        .route("/mqtt-inputs/{id}", delete(remove_input))
}

/// `GET /api/mqtt-inputs`: the MQTT topics your sensors are read from,
/// and whether the server has a broker to read them on.
#[derive(serde::Serialize)]
struct Inputs {
    /// The admin has turned the MQTT broker on (Email and Home Assistant).
    broker: bool,
    inputs: Vec<MqttInput>,
}

async fn inputs(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Inputs>> {
    let server = notifications::server(&s.pool).await?;
    Ok(Json(Inputs {
        broker: server.mqtt_enabled && server.mqtt_host.is_some(),
        inputs: mqtt_inputs::list(&s.pool, me.id).await?,
    }))
}

/// `POST /api/mqtt-inputs`: listens to a topic for a humidity sensor or a
/// scale. The broker connection starts again to subscribe to it.
async fn add_input(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveMqttInput>,
) -> AppResult<(StatusCode, Json<MqttInput>)> {
    let input = mqtt_inputs::create(&s.pool, me.id, body).await?;
    s.notify.reload_mqtt();
    Ok((StatusCode::CREATED, Json(input)))
}

async fn remove_input(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    mqtt_inputs::delete(&s.pool, me.id, id).await?;
    s.notify.reload_mqtt();
    Ok(StatusCode::NO_CONTENT)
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
        crate::secrets::unreadable(&s.pool).await?,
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
    let unreadable = crate::secrets::unreadable(&s.pool).await?;
    Ok(Json(notifications::integrations(row, status, unreadable)))
}
