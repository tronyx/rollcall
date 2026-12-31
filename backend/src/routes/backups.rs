//! Backups, for admins: the schedule, the list, making one now, downloading,
//! deleting, checking, and restoring one from the list or from an upload;
//! the password they are protected with and the remote storage they are
//! copied to.

use crate::openapi::area;
use crate::{
    AppState,
    auth::Admin,
    backup::{self, BackupFile, BackupSettings, Restored, remote},
    error::{AppError, AppResult},
    jobs,
    repo::jobs::Job,
};
use axum::{
    Json,
    body::{Body, HttpBody},
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::BodyExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use utoipa_axum::{router::OpenApiRouter, routes};

/// The largest backup that can be uploaded to restore. The handler counts
/// the bytes itself as they come in: it reads the body as a stream, which
/// axum's own body limit doesn't cover.
const MAX_UPLOAD_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// The header a restore carries a protected backup's password in,
/// percent-encoded. A header rather than the address, which ends up in
/// logs, and the body of an uploaded restore is the file itself.
pub const PASSWORD_HEADER: &str = "x-backup-password";

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Backups",
        OpenApiRouter::default()
            .routes(routes!(overview, create))
            .routes(routes!(update_settings))
            .routes(routes!(set_password))
            .routes(routes!(save_remote))
            .routes(routes!(test_remote))
            .routes(routes!(download, remove))
            .routes(routes!(check))
            .routes(routes!(restore_saved))
            .routes(routes!(restore_upload)),
    )
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = BackupOverview)]
struct Overview {
    settings: BackupSettings,
    /// Where backups are copied to, and how the last copy went.
    remote: remote::RemoteSettings,
    /// `BACKUP_DIR`, so the admin knows where the files are.
    folder: String,
    backups: Vec<BackupFile>,
}

#[utoipa::path(
    get,
    path = "/admin/backups",
    summary = "Backups: the files, the schedule and the remote storage",
    responses((status = 200, body = Overview)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn overview(State(s): State<AppState>, _: Admin) -> AppResult<Json<Overview>> {
    let mut backups = backup::list(&s.backups).await?;
    let mut checks = backup::check::all(&s.pool).await?;
    for b in &mut backups {
        b.check = checks.remove(&b.name);
    }
    Ok(Json(Overview {
        settings: backup::settings(&s.pool).await?,
        remote: remote::settings(&s.pool).await?,
        folder: s.backups.display().to_string(),
        backups,
    }))
}

#[utoipa::path(
    put,
    path = "/admin/backups/settings",
    summary = "Change the backup schedule",
    responses((status = 200, body = BackupSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update_settings(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<BackupSettings>,
) -> AppResult<Json<BackupSettings>> {
    Ok(Json(backup::update_settings(&s.pool, &body).await?))
}

/// `PUT /api/admin/backups/password`. Not `Debug`: it is never logged.
#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = BackupPassword)]
struct SetPassword {
    /// The new password; empty or left out removes it.
    password: Option<String>,
}

/// Sets or removes the password new backups are encrypted with.
#[utoipa::path(
    put,
    path = "/admin/backups/password",
    summary = "Set or remove the password new backups are protected with",
    responses((status = 200, body = BackupSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn set_password(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<SetPassword>,
) -> AppResult<Json<BackupSettings>> {
    Ok(Json(
        backup::set_password(&s.pool, body.password.as_deref()).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/admin/backups/remote",
    summary = "Change the remote storage backups are copied to",
    responses((status = 200, body = remote::RemoteSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn save_remote(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<remote::SaveRemote>,
) -> AppResult<Json<remote::RemoteSettings>> {
    Ok(Json(remote::save(&s.pool, body).await?))
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = BackupRemoteTest)]
struct RemoteTest {
    /// How many backups are there now.
    backups: usize,
}

/// Lists the saved remote storage, to show that the address and keys
/// work. What is wrong, in the storage's own words, when they don't.
#[utoipa::path(
    post,
    path = "/admin/backups/remote/test",
    summary = "Try the saved remote storage",
    responses((status = 200, body = RemoteTest)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn test_remote(State(s): State<AppState>, _: Admin) -> AppResult<Json<RemoteTest>> {
    let unusable = |e: anyhow::Error| AppError::BadRequest(format!("{e:#}"));
    // Tried whether copying is turned on or not.
    let target = remote::target_saved(&s.pool).await.map_err(unusable)?;
    let found = target.list(&remote::client()).await.map_err(unusable)?;
    Ok(Json(RemoteTest {
        backups: found.len(),
    }))
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
struct CreateQuery {
    /// Answer at once with a background job (`202`) instead of waiting
    /// for the backup (`201`).
    #[serde(default)]
    background: bool,
}

/// Makes a backup now: written, checked and copied to the remote storage
/// as the settings say. It waits and answers with the file, as it always
/// has, unless `?background=true`, which answers with a job to follow.
#[utoipa::path(
    post,
    path = "/admin/backups",
    summary = "Make a backup now",
    params(CreateQuery),
    responses(
        (status = 201, description = "The backup that was made.", body = backup::BackupFile),
        (status = 202, description = "With `background=true`: the job that is making it.", body = Job),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn create(
    State(s): State<AppState>,
    Admin(me): Admin,
    Query(how): Query<CreateQuery>,
) -> AppResult<Response> {
    if !how.background {
        let file = backup::run_now(&s.pool, &s.uploads, &s.backups).await?;
        return Ok((StatusCode::CREATED, Json(file)).into_response());
    }
    let (pool, uploads, dir) = (s.pool.clone(), s.uploads.clone(), s.backups.clone());
    let job: Job = jobs::start(
        &s.pool,
        &s.events,
        me.id,
        jobs::BACKUP,
        &["backups"],
        move |progress| async move {
            let file = backup::run_with(&pool, &uploads, &dir, &progress).await?;
            Ok(serde_json::to_value(file).map_err(anyhow::Error::from)?)
        },
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

fn checked(name: &str) -> AppResult<&str> {
    if backup::backup_name_ok(name) {
        Ok(name)
    } else {
        Err(AppError::NotFound("backup"))
    }
}

#[utoipa::path(
    get,
    path = "/admin/backups/{name}",
    summary = "Download a backup",
    responses((status = 200, description = "The backup file: a ZIP, or an encrypted file when it is password-protected.", body = crate::openapi::File, content_type = "application/octet-stream")),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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
    // A protected backup isn't a zip until it is decrypted.
    let kind = if name.ends_with(".zip") {
        "application/zip"
    } else {
        "application/octet-stream"
    };
    Ok((
        [
            (header::CONTENT_TYPE, kind.to_string()),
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

#[utoipa::path(
    delete,
    path = "/admin/backups/{name}",
    summary = "Delete a backup",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn remove(
    State(s): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
) -> AppResult<StatusCode> {
    match tokio::fs::remove_file(s.backups.join(checked(&name)?)).await {
        Ok(()) => {
            backup::check::forget(&s.pool, &name).await?;
            Ok(StatusCode::NO_CONTENT)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(AppError::NotFound("backup")),
        Err(e) => Err(anyhow::Error::from(e).into()),
    }
}

/// A protected backup's password, from a request that brought one.
fn password_from(headers: &HeaderMap) -> AppResult<Option<String>> {
    let Some(value) = headers.get(PASSWORD_HEADER) else {
        return Ok(None);
    };
    let bad = || AppError::BadRequest("the backup password in the request can't be read".into());
    let bytes = percent_decode(value.as_bytes()).ok_or_else(bad)?;
    let password = String::from_utf8(bytes).map_err(|_| bad())?;
    Ok(Some(password).filter(|p| !p.is_empty()))
}

/// `%41` to `A`; None for a `%` that isn't followed by two hex digits.
fn percent_decode(raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    Some(out)
}

/// `POST /api/admin/backups/{name}/check`, with `{"password": ...}` for a
/// protected backup made with another password than the saved one.
#[derive(Default, Deserialize, utoipa::ToSchema)]
#[schema(as = BackupCheckBody)]
struct CheckBody {
    password: Option<String>,
}

/// Checks that a backup from the list can be restored, as a background
/// job (`202`): it is read back and loaded into a throwaway database, and
/// nothing here changes. A protected backup that the saved password
/// doesn't open is refused at once, asking for its password.
#[utoipa::path(
    post,
    path = "/admin/backups/{name}/check",
    summary = "Check that a backup can be restored",
    request_body(content = Option<CheckBody>, description = "Optional: the password of a protected backup made with another password than the saved one."),
    responses((status = 202, body = Job)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn check(
    State(s): State<AppState>,
    Admin(me): Admin,
    Path(name): Path<String>,
    body: axum::body::Bytes,
) -> AppResult<(StatusCode, Json<Job>)> {
    let name = checked(&name)?.to_string();
    let path = s.backups.join(&name);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Err(AppError::NotFound("backup"));
    }
    // The body is optional: most checks send none.
    let password = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        serde_json::from_slice::<CheckBody>(&body)
            .map_err(|_| AppError::BadRequest("The request body isn't valid JSON.".into()))?
            .password
    };
    // Tried here, so a missing or wrong password is asked for now rather
    // than found by the job.
    let unlocked = backup::unlock(&s.pool, &path, password.as_deref()).await?;
    let (pool, dir) = (s.pool.clone(), s.backups.clone());
    let job = jobs::start(
        &s.pool,
        &s.events,
        me.id,
        jobs::BACKUP_CHECK,
        &["backups"],
        move |progress| async move {
            let check =
                backup::check::run_unlocked(&pool, &dir, &name, unlocked, &progress).await?;
            Ok(serde_json::to_value(check).map_err(anyhow::Error::from)?)
        },
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

/// Replaces everything with a backup from the list. Everyone, including
/// you, is signed out.
#[utoipa::path(
    post,
    path = "/admin/backups/{name}/restore",
    summary = "Restore a backup from the list",
    params(RestoreQuery, ("X-Backup-Password" = Option<String>, Header, description = "The password of a protected backup, percent-encoded.")),
    responses((status = 200, body = Restored)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn restore_saved(
    State(s): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
    Query(how): Query<RestoreQuery>,
    headers: HeaderMap,
) -> AppResult<Json<Restored>> {
    let path = s.backups.join(checked(&name)?);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Err(AppError::NotFound("backup"));
    }
    let options = how.options(&headers)?;
    let restored = backup::restore_opts(&s.pool, &s.uploads, &path, &options).await?;
    after_restore(&s).await?;
    Ok(Json(restored))
}

/// `?without_secrets=true` restores a backup whose saved secrets were
/// encrypted with another `SECRET_KEY`, leaving them to be entered again.
#[derive(Debug, Default, serde::Deserialize, utoipa::IntoParams)]
struct RestoreQuery {
    #[serde(default)]
    without_secrets: bool,
}

impl RestoreQuery {
    fn options(&self, headers: &HeaderMap) -> AppResult<backup::RestoreOptions> {
        Ok(backup::RestoreOptions {
            without_secrets: self.without_secrets,
            password: password_from(headers)?,
        })
    }
}

/// The backup may pick another AI step and other log files, and has its
/// own printers and MQTT broker.
async fn after_restore(s: &AppState) -> AppResult<()> {
    // The connectors and their keys are the backup's now. Every tunnel is
    // closed, before anything below can fail: a connector whose key is still
    // good connects again, and one whose key is gone can't.
    s.connectors.close_all();
    crate::secrets::migrate_and_log(&s.pool).await;
    crate::repo::ai::apply(&s.pool, &s.scraper).await?;
    s.logging.load(&s.pool).await;
    s.printers.restart_all().await;
    s.notify.reload_mqtt();
    // No bank rates after the restore: fetch them soon, not in a day.
    if !crate::repo::rates::has_bank_rates(&s.pool).await? {
        s.rates.wake();
    }
    Ok(())
}

/// The same, with the backup file as the request body.
#[utoipa::path(
    post,
    path = "/admin/restore",
    summary = "Restore a backup you upload",
    params(RestoreQuery, ("X-Backup-Password" = Option<String>, Header, description = "The password of a protected backup, percent-encoded.")),
    request_body(content = crate::openapi::File, content_type = "application/octet-stream", description = "The backup file, as it was downloaded. At most 4 GB."),
    responses((status = 200, body = Restored)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn restore_upload(
    State(s): State<AppState>,
    _: Admin,
    Query(how): Query<RestoreQuery>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<Restored>> {
    let options = how.options(&headers)?;
    let restored = restore_from(&s, body, MAX_UPLOAD_BYTES, &options).await?;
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
    options: &backup::RestoreOptions,
) -> AppResult<Restored> {
    tokio::fs::create_dir_all(s.backups.as_ref())
        .await
        .map_err(anyhow::Error::from)?;
    let tmp = s
        .backups
        .join(format!(".upload-{}.zip", crate::db::new_id()));
    let result = match save_upload(body, &tmp, max).await {
        Ok(()) => backup::restore_opts(&s.pool, &s.uploads, &tmp, options).await,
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

    #[test]
    fn a_password_travels_percent_encoded() {
        let with = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(PASSWORD_HEADER, v.parse().unwrap());
            password_from(&h)
        };
        assert_eq!(password_from(&HeaderMap::new()).unwrap(), None);
        assert_eq!(with("plain-pass").unwrap().as_deref(), Some("plain-pass"));
        assert_eq!(
            with("caf%C3%A9%20%26%20th%C3%A9%25").unwrap().as_deref(),
            Some("café & thé%")
        );
        assert!(with("half%2").is_err());
        assert!(with("not%zzhex").is_err());
        assert!(with("%ff%fe").is_err(), "not text");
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
