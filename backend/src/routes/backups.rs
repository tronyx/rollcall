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
    body::{Body, HttpBody},
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use http_body_util::BodyExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

/// The largest backup that can be uploaded to restore. The handler counts
/// the bytes itself as they come in: it reads the body as a stream, which
/// axum's own body limit doesn't cover.
const MAX_UPLOAD_BYTES: u64 = 4 * 1024 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/backups", get(overview).post(create))
        .route("/admin/backups/settings", put(update_settings))
        .route("/admin/backups/{name}", get(download).delete(remove))
        .route("/admin/backups/{name}/restore", post(restore_saved))
        .route("/admin/restore", post(restore_upload))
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
    let restored = restore_from(&s, body, MAX_UPLOAD_BYTES, how.without_secrets).await?;
    after_restore(&s).await?;
    Ok(Json(restored))
}

/// Saves an uploaded backup of up to `max` bytes next to the others, under
/// a name that isn't listed, and restores it. The file is gone afterwards,
/// however it went.
async fn restore_from(
    s: &AppState,
    body: Body,
    max: u64,
    without_secrets: bool,
) -> AppResult<Restored> {
    tokio::fs::create_dir_all(s.backups.as_ref())
        .await
        .map_err(anyhow::Error::from)?;
    let tmp = s
        .backups
        .join(format!(".upload-{}.zip", crate::db::new_id()));
    let result = match save_upload(body, &tmp, max).await {
        Ok(()) => backup::restore_with(&s.pool, &s.uploads, &tmp, without_secrets).await,
        Err(e) => Err(e),
    };
    let _ = tokio::fs::remove_file(&tmp).await;
    result
}

/// Writes an upload to a new file at `path` as it comes in, stopping with
/// a 413 once it passes `max` bytes.
async fn save_upload(mut body: Body, path: &std::path::Path, max: u64) -> AppResult<()> {
    let too_large = || {
        AppError::TooLarge(format!(
            "A backup can be up to {} to upload. Put a bigger one in the backups folder and \
             restore it from the list.",
            if max >= 1 << 30 {
                format!("{} GB", max >> 30)
            } else {
                format!("{} bytes", max)
            }
        ))
    };
    if body.size_hint().lower() > max {
        return Err(too_large());
    }
    // A backup holds every account's data and the instance's secrets:
    // while it waits here, only Rollcall's own user can read it.
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await.map_err(anyhow::Error::from)?;
    let mut size = 0u64;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| AppError::BadRequest(format!("upload failed: {e}")))?;
        if let Some(data) = frame.data_ref() {
            size += data.len() as u64;
            if size > max {
                return Err(too_large());
            }
            file.write_all(data).await.map_err(anyhow::Error::from)?;
        }
    }
    file.flush().await.map_err(anyhow::Error::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    fn pieces(n: usize) -> Body {
        Body::from_stream(stream::iter(
            (0..n).map(|_| Ok::<_, std::io::Error>(vec![7u8; 1024])),
        ))
    }

    #[tokio::test]
    async fn an_uploaded_backup_has_a_size_limit_and_is_private() {
        let dir = std::env::temp_dir().join(format!("rollcall-restore-{}", crate::db::new_id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();

        let kept = dir.join("kept.zip");
        save_upload(pieces(4), &kept, 4096).await.unwrap();
        assert_eq!(tokio::fs::metadata(&kept).await.unwrap().len(), 4096);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&kept).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "only Rollcall's user reads it");
        }
        // An upload never writes over a file that's there.
        assert!(save_upload(pieces(1), &kept, 4096).await.is_err());

        // One byte over, with no length given first: stopped as it passes.
        let over = dir.join("over.zip");
        let e = save_upload(pieces(5), &over, 4096).await.unwrap_err();
        assert!(matches!(e, AppError::TooLarge(_)), "{e}");
        assert!(tokio::fs::metadata(&over).await.unwrap().len() <= 4096);
        // With the length given, before anything is written.
        let known = dir.join("known.zip");
        let e = save_upload(Body::from(vec![0u8; 8192]), &known, 4096)
            .await
            .unwrap_err();
        assert!(matches!(e, AppError::TooLarge(_)), "{e}");
        assert!(!known.exists());

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }
}
