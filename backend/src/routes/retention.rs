//! Settings › Data kept, for admins: how long activity and full humidity
//! history are kept.

use crate::openapi::area;
use crate::{
    AppState,
    auth::Admin,
    error::{AppError, AppResult},
    repo::retention::{self, MAX_DAYS, RetentionSettings, UpdateRetentionSettings},
};
use axum::{Json, extract::State};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Data kept",
        OpenApiRouter::default().routes(routes!(settings, update)),
    )
}

#[utoipa::path(
    get,
    path = "/admin/retention",
    summary = "Data kept",
    description = "How many days of activity are kept, and how many days of humidity readings are kept in full. Null keeps everything, which is the default.",
    responses((status = 200, body = RetentionSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn settings(State(s): State<AppState>, _: Admin) -> AppResult<Json<RetentionSettings>> {
    Ok(Json(retention::settings(&s.pool).await?))
}

#[utoipa::path(
    put,
    path = "/admin/retention",
    summary = "Change the data kept",
    description = "Changes only what it names. Each is 1 to 36500 days, or null to keep everything. A clean-up applies them once a day: older activity is deleted, but each spool keeps its newest entry and a drying spool the one that says when it began drying. Older humidity readings are thinned to the last of each day (UTC) for each spool and each location.",
    request_body = UpdateRetentionSettings,
    responses((status = 200, body = RetentionSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<UpdateRetentionSettings>,
) -> AppResult<Json<RetentionSettings>> {
    let check = |n: Option<Option<i64>>, what: &str| -> AppResult<Option<Option<u32>>> {
        match n {
            Some(Some(days)) => match u32::try_from(days) {
                Ok(d) if (1..=MAX_DAYS).contains(&d) => Ok(Some(Some(d))),
                _ => Err(AppError::BadRequest(format!(
                    "keep {what} for 1 to {MAX_DAYS} days, or nothing to keep all of it"
                ))),
            },
            Some(None) => Ok(Some(None)),
            None => Ok(None),
        }
    };
    let activity = check(body.activity_keep_days, "activity")?;
    let humidity = check(body.humidity_full_days, "humidity readings in full")?;
    let mut now = retention::settings(&s.pool).await?;
    if let Some(a) = activity {
        now.activity_keep_days = a;
    }
    if let Some(h) = humidity {
        now.humidity_full_days = h;
    }
    retention::save(&s.pool, now).await?;
    Ok(Json(now))
}
