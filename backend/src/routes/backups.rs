//! Backups, for admins: the schedule, the list, making one now, downloading,
//! deleting, and restoring one from the list or from an upload.

use crate::{
    AppState,
    auth::Admin,
    backup::{self, BackupFile, BackupSettings, Restored},
    error::{AppError, AppResult},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use http_body_util::BodyExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

/// The largest backup that can be uploaded to restore.
const MAX_UPLOAD_BYTES: usize = 4 * 1024 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/backups", get(overview).post(create))
        .route("/admin/backups/settings", put(update_settings))
        .route("/admin/backups/{name}", get(download).delete(remove))
        .route("/admin/backups/{name}/restore", post(restore_saved))
        .route(
            "/admin/restore",
            post(restore_upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
}

#[derive(Serialize)]
struct Overview {
    settings: BackupSettings,
    /// `BACKUP_DIR`, so the admin knows where the files are.
    folder: String,
    backups: Vec<BackupFile>,
}

async fn overview(State(s): State<AppState>, _: Admin) -> AppResult<Json<Overview>> {
    Ok(Json(Overview {
        settings: backup::settings(&s.pool).await?,
        folder: s.backups.display().to_string(),
        backups: backup::list(&s.backups).await?,
    }))
}

async fn update_settings(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<BackupSettings>,
) -> AppResult<Json<BackupSettings>> {
    Ok(Json(backup::update_settings(&s.pool, &body).await?))
}

async fn create(State(s): State<AppState>, _: Admin) -> AppResult<(StatusCode, Json<BackupFile>)> {
    let file = backup::run_now(&s.pool, &s.uploads, &s.backups).await?;
    Ok((StatusCode::CREATED, Json(file)))
}

fn checked(name: &str) -> AppResult<&str> {
    if backup::backup_name_ok(name) {
        Ok(name)
    } else {
        Err(AppError::NotFound("backup"))
    }
}

async fn download(
    State(s): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
) -> AppResult<Response> {
    let path = s.backups.join(checked(&name)?);
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::NotFound("backup"));
        }
        Err(e) => return Err(anyhow::Error::from(e).into()),
    };
    let len = file.metadata().await.map_err(anyhow::Error::from)?.len();
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file));
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        body,
    )
        .into_response())
}

async fn remove(
    State(s): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
) -> AppResult<StatusCode> {
    match tokio::fs::remove_file(s.backups.join(checked(&name)?)).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(AppError::NotFound("backup")),
        Err(e) => Err(anyhow::Error::from(e).into()),
    }
}

/// Replaces everything with a backup from the list. Everyone, including
/// you, is signed out.
async fn restore_saved(
    State(s): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
    Query(how): Query<RestoreQuery>,
) -> AppResult<Json<Restored>> {
    let path = s.backups.join(checked(&name)?);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Err(AppError::NotFound("backup"));
    }
    let restored = backup::restore_with(&s.pool, &s.uploads, &path, how.without_secrets).await?;
    after_restore(&s).await?;
    Ok(Json(restored))
}

/// `?without_secrets=true` restores a backup whose saved secrets were
/// encrypted with another `SECRET_KEY`, leaving them to be entered again.
#[derive(Debug, Default, serde::Deserialize)]
struct RestoreQuery {
    #[serde(default)]
    without_secrets: bool,
}

/// The backup may pick another AI step, and has its own printers and
/// MQTT broker.
async fn after_restore(s: &AppState) -> AppResult<()> {
    crate::secrets::migrate_and_log(&s.pool).await;
    crate::repo::ai::apply(&s.pool, &s.scraper).await?;
    s.printers.restart_all().await;
    s.notify.reload_mqtt();
    Ok(())
}

/// The same, with the backup file as the request body.
async fn restore_upload(
    State(s): State<AppState>,
    _: Admin,
    Query(how): Query<RestoreQuery>,
    body: Body,
) -> AppResult<Json<Restored>> {
    tokio::fs::create_dir_all(s.backups.as_ref())
        .await
        .map_err(anyhow::Error::from)?;
    let tmp = s
        .backups
        .join(format!(".upload-{}.zip", crate::db::new_id()));
    let result = async {
        let mut file = tokio::fs::File::create(&tmp)
            .await
            .map_err(anyhow::Error::from)?;
        let mut body = body;
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| AppError::BadRequest(format!("upload failed: {e}")))?;
            if let Some(data) = frame.data_ref() {
                file.write_all(data).await.map_err(anyhow::Error::from)?;
            }
        }
        file.flush().await.map_err(anyhow::Error::from)?;
        drop(file);
        backup::restore_with(&s.pool, &s.uploads, &tmp, how.without_secrets).await
    }
    .await;
    let _ = tokio::fs::remove_file(&tmp).await;
    let restored = result?;
    after_restore(&s).await?;
    Ok(Json(restored))
}
