//! Settings › Logging, for admins: the log's level, how often a new file
//! starts, how many are kept, and the files themselves.

use crate::openapi::area;
use crate::{
    AppState,
    auth::Admin,
    error::{AppError, AppResult},
    logging::{LoggingSettings, MAX_KEEP, UpdateLoggingSettings},
};
use axum::{
    Json,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Logging",
        OpenApiRouter::default()
            .routes(routes!(settings, update))
            .routes(routes!(download)),
    )
}

#[utoipa::path(
    get,
    path = "/admin/logging",
    summary = "Log settings",
    description = "The log's level now and the default it goes back to, how often a new log file starts and how many are kept (as saved here, and as the environment sets them), and the folder the files are written to.",
    responses((status = 200, body = LoggingSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn settings(State(s): State<AppState>, _: Admin) -> Json<LoggingSettings> {
    Json(s.logging.settings())
}

#[utoipa::path(
    put,
    path = "/admin/logging",
    summary = "Change the log settings",
    description = "A level other than the default lasts 24 hours, or until Rollcall restarts. It can't be changed while `RUST_LOG` is set. How often a new file starts and how many are kept are saved, and null goes back to `LOG_ROTATION` and `LOG_KEEP`; both apply at once.",
    request_body = UpdateLoggingSettings,
    responses((status = 200, body = LoggingSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<UpdateLoggingSettings>,
) -> AppResult<Json<LoggingSettings>> {
    if let Some(Some(keep)) = body.keep
        && !(1..=MAX_KEEP).contains(&keep)
    {
        return Err(AppError::BadRequest(format!(
            "keep 1 to {MAX_KEEP} log files, or nothing for the default"
        )));
    }
    if let Some(level) = body.level {
        s.logging.set_level(level).map_err(AppError::BadRequest)?;
    }
    if body.rotation.is_some() || body.keep.is_some() {
        let now = s.logging.settings();
        let rotation = body.rotation.unwrap_or(now.rotation);
        let keep = body.keep.unwrap_or(now.keep);
        s.logging.set_files(&s.pool, rotation, keep).await?;
    }
    Ok(Json(s.logging.settings()))
}

#[utoipa::path(
    get,
    path = "/admin/logs.zip",
    summary = "Download the log files",
    description = "The log files in `LOG_DIR`, in one ZIP. A 404 when Rollcall logs only to the console.",
    responses((status = 200, description = "A ZIP file.", body = crate::openapi::File, content_type = "application/zip")),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn download(State(s): State<AppState>, _: Admin) -> AppResult<Response> {
    let logging = s.logging.clone();
    let zipped = tokio::task::spawn_blocking(move || logging.zip())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(AppError::NotFound("log folder"))?
        .map_err(AppError::Internal)?;
    let name = format!(
        "rollcall-logs-{}.zip",
        chrono::Utc::now().format("%Y%m%d-%H%M")
    );
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        zipped,
    )
        .into_response())
}
