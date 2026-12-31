use crate::openapi::area;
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
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Notifications",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(update, remove))
            .routes(routes!(test))
            .routes(routes!(integrations, save_integrations))
            .routes(routes!(test_email))
            .routes(routes!(inputs, add_input))
            .routes(routes!(remove_input)),
    )
}

/// `GET /api/mqtt-inputs`: the MQTT topics your sensors are read from,
/// and whether the server has a broker to read them on.
#[derive(serde::Serialize, utoipa::ToSchema)]
#[schema(as = MqttInputs)]
struct Inputs {
    /// The admin has turned the MQTT broker on (Settings › Home Assistant).
    broker: bool,
    inputs: Vec<MqttInput>,
}

#[utoipa::path(
    get,
    path = "/mqtt-inputs",
    summary = "The MQTT topics Rollcall listens to for sensors and scales",
    responses((status = 200, body = Inputs)),
)]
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
#[utoipa::path(
    post,
    path = "/mqtt-inputs",
    summary = "Listen to an MQTT topic for a humidity sensor or a scale",
    responses((status = 201, body = MqttInput)),
)]
async fn add_input(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveMqttInput>,
) -> AppResult<(StatusCode, Json<MqttInput>)> {
    let input = mqtt_inputs::create(&s.pool, me.id, body).await?;
    s.notify.reload_mqtt();
    Ok((StatusCode::CREATED, Json(input)))
}

#[utoipa::path(
    delete,
    path = "/mqtt-inputs/{id}",
    summary = "Stop listening to an MQTT topic",
    responses((status = 204)),
)]
async fn remove_input(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    mqtt_inputs::delete(&s.pool, me.id, id).await?;
    s.notify.reload_mqtt();
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/notifications/channels",
    summary = "Your notification channels",
    responses((status = 200, body = [Channel])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Channel>>> {
    Ok(Json(notifications::list(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/notifications/channels",
    summary = "Add a notification channel",
    responses((status = 201, body = Channel)),
)]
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

#[utoipa::path(
    put,
    path = "/notifications/channels/{id}",
    summary = "Change a notification channel",
    responses((status = 200, body = Channel)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveChannel>,
) -> AppResult<Json<Channel>> {
    super::check_target(&s, &me, body.url.as_deref()).await?;
    Ok(Json(notifications::update(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/notifications/channels/{id}",
    summary = "Delete a notification channel",
    responses((status = 204)),
)]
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
#[utoipa::path(
    post,
    path = "/notifications/channels/{id}/test",
    summary = "Send a test message to a channel",
    description = "503 with the reason when it doesn't arrive.",
    responses((status = 200, body = Channel)),
)]
async fn test(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Channel>> {
    let c = notifications::get(&s.pool, me.id, id).await?;
    s.notify.test(&c).await.map_err(|e| {
        // Nothing was tried: a hosted Rollcall refused the address, and
        // says only that.
        AppError::Unavailable(if e.contains(crate::net::HOSTED_ONLY) {
            crate::net::HOSTED_ONLY.into()
        } else {
            format!("The test didn't go through: {e}.")
        })
    })?;
    Ok(Json(notifications::get(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    get,
    path = "/admin/integrations",
    summary = "The MQTT broker and Home Assistant settings",
    responses((status = 200, body = Integrations)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn integrations(State(s): State<AppState>, _: Admin) -> AppResult<Json<Integrations>> {
    let row = notifications::server(&s.pool).await?;
    Ok(Json(notifications::integrations(
        row,
        s.notify.mqtt_status(),
        crate::secrets::unreadable(&s.pool).await?,
    )))
}

#[utoipa::path(
    put,
    path = "/admin/integrations",
    summary = "Change the MQTT broker and Home Assistant settings",
    responses((status = 200, body = Integrations)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn save_integrations(
    State(s): State<AppState>,
    _: Admin,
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

/// `POST /api/admin/integrations/test-email`.
#[derive(serde::Deserialize, utoipa::ToSchema)]
struct TestEmail {
    /// Who gets the test.
    to: String,
}

/// Sends a test email with the saved mail server. 503 with the reason when
/// it doesn't go through.
#[utoipa::path(
    post,
    path = "/admin/integrations/test-email",
    summary = "Send a test email with the saved mail server",
    description = "503 with the reason when it doesn't go through.",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn test_email(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<TestEmail>,
) -> AppResult<StatusCode> {
    crate::mail::address(&body.to, "To").map_err(AppError::BadRequest)?;
    let server = notifications::server(&s.pool).await?;
    crate::mail::send(
        &server,
        crate::mail::Mail {
            to: body.to,
            subject: "Rollcall test email".into(),
            text: "This is a test from Rollcall. Your mail server settings work.".into(),
            ..Default::default()
        },
    )
    .await
    .map_err(|e| {
        // Nothing was tried: a hosted Rollcall refused the mail server's
        // address, and says only that.
        AppError::Unavailable(if e == crate::net::HOSTED_ONLY {
            e
        } else {
            format!("The test didn't go through: {e}.")
        })
    })?;
    Ok(StatusCode::NO_CONTENT)
}
