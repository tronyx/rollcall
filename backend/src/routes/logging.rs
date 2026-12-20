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
    body::Body,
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
    // Everything is checked before anything changes, and the level, which
    // can't fail, changes last.
    if let Some(Some(keep)) = body.keep
        && !(1..=MAX_KEEP).contains(&keep)
    {
        return Err(AppError::BadRequest(format!(
            "keep 1 to {MAX_KEEP} log files, or nothing for the default"
        )));
    }
    if body.level.is_some() {
        s.logging.check_level().map_err(AppError::BadRequest)?;
    }
    if body.rotation.is_some() || body.keep.is_some() {
        let now = s.logging.settings();
        let rotation = body.rotation.unwrap_or(now.rotation);
        let keep = body.keep.unwrap_or(now.keep);
        s.logging.set_files(&s.pool, rotation, keep).await?;
    }
    if let Some(level) = body.level {
        s.logging.set_level(level).map_err(AppError::BadRequest)?;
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
    let path = tokio::task::spawn_blocking(move || logging.zip_file())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(AppError::NotFound("log folder"))?
        .map_err(AppError::Internal)?;
    let opened = async {
        let file = tokio::fs::File::open(&path).await?;
        let len = file.metadata().await?.len();
        Ok::<_, std::io::Error>((file, len))
    }
    .await;
    let (file, len) = match opened {
        Ok(o) => o,
        Err(e) => {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(AppError::Internal(e.into()));
        }
    };
    let name = format!(
        "rollcall-logs-{}.zip",
        chrono::Utc::now().format("%Y%m%d-%H%M")
    );
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        Body::from_stream(Gone {
            stream: Some(tokio_util::io::ReaderStream::new(file)),
            path,
        }),
    )
        .into_response())
}

/// The zip as it's sent, deleted once the download ends however it ends.
/// It's closed first, as Windows won't delete an open file.
struct Gone {
    stream: Option<tokio_util::io::ReaderStream<tokio::fs::File>>,
    path: std::path::PathBuf,
}

impl futures_util::Stream for Gone {
    type Item = std::io::Result<axum::body::Bytes>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        match self.stream.as_mut() {
            Some(s) => std::pin::Pin::new(s).poll_next(cx),
            None => std::task::Poll::Ready(None),
        }
    }
}

impl Drop for Gone {
    fn drop(&mut self) {
        self.stream.take();
        let _ = std::fs::remove_file(&self.path);
    }
}
