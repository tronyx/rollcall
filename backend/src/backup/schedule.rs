//! The backup settings and the schedule: when backups run by themselves and
//! what happens after one is written.

use super::{BackupFile, check, create_with, crypt, list, prune_but, remote};
use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    jobs::Progress,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

/// How often Rollcall backs up by itself, and how many backups it keeps.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct BackupSettings {
    pub enabled: bool,
    pub interval_hours: i32,
    pub keep: i32,
    /// Check each backup after it is made ([`check`]). Left out of a save,
    /// it stays as it is.
    #[serde(default)]
    pub check_after: Option<bool>,
    /// Whether a backup password is saved, so backups are encrypted. The
    /// password itself is never given back; [`set_password`] changes it.
    #[serde(default, deserialize_with = "not_taken")]
    #[sqlx(skip)]
    #[schema(read_only)]
    pub password_set: bool,
    #[serde(default, deserialize_with = "not_taken")]
    #[schema(read_only)]
    pub last_backup_at: Option<DateTime<Utc>>,
    /// Why the automatic backup has been failing, and since when; None
    /// once one works.
    #[serde(default, deserialize_with = "not_taken")]
    #[schema(read_only)]
    pub last_error: Option<String>,
    #[serde(default, deserialize_with = "not_taken")]
    #[schema(read_only)]
    pub last_error_at: Option<DateTime<Utc>>,
}

/// A field that is only ever sent: whatever a save brings for it is read
/// past and dropped. (`skip_deserializing` does the same, but it also
/// takes the field out of the API's description, where an answer has it.)
fn not_taken<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default,
{
    serde::de::IgnoredAny::deserialize(d).map(|_| T::default())
}

pub async fn settings(db: &Db) -> AppResult<BackupSettings> {
    let mut s: BackupSettings = db
        .one(q(
            "SELECT backup_enabled AS enabled, backup_interval_hours AS interval_hours, \
             backup_keep AS keep, backup_check_after AS check_after, last_backup_at, \
             last_backup_error AS last_error, last_backup_error_at AS last_error_at \
             FROM app_settings",
        ))
        .await?;
    s.password_set = stored_password(db).await?.is_some();
    Ok(s)
}

async fn stored_password(db: &Db) -> AppResult<Option<String>> {
    let stored: Option<String> = db
        .scalar(q("SELECT backup_password FROM app_settings"))
        .await?;
    Ok(stored.filter(|p| !p.is_empty()))
}

/// The password backups are encrypted with; None when there is none. One
/// that is saved but can't be read (it was encrypted with another
/// `SECRET_KEY`) is an error, so a backup is never written unprotected
/// by accident.
pub(super) async fn saved_password(db: &Db) -> Result<Option<String>> {
    match stored_password(db).await.map_err(|e| anyhow!("{e}"))? {
        None => Ok(None),
        Some(stored) => crate::secrets::open(&stored).map(Some).context(
            "the backup password can't be read with this server's SECRET_KEY; set the \
             password again under Settings › Backups",
        ),
    }
}

/// Sets the password new backups are encrypted with; None or empty
/// removes it, and new backups are plain zip files again. Backups already
/// made keep the password they were made with.
pub async fn set_password(db: &Db, password: Option<&str>) -> AppResult<BackupSettings> {
    let password = password.filter(|p| !p.is_empty());
    if let Some(p) = password {
        let chars = p.chars().count();
        if chars < crypt::MIN_PASSWORD_CHARS {
            return Err(AppError::BadRequest(format!(
                "a backup password is at least {} characters",
                crypt::MIN_PASSWORD_CHARS
            )));
        }
        if chars > 1000 {
            return Err(AppError::BadRequest(
                "a backup password is at most 1000 characters".into(),
            ));
        }
    }
    db.run(
        q("UPDATE app_settings SET backup_password = $1, updated_at = $2")
            .bind(password.map(crate::secrets::seal))
            .bind(now()),
    )
    .await?;
    settings(db).await
}

/// Notes that the automatic backup failed. The time is the first failure
/// since one worked, so a backup that fails every minute is one thing to
/// tell, not one a minute.
async fn failed(db: &Db, why: &str) -> AppResult<()> {
    let why: String = why.chars().take(500).collect();
    db.run(
        q("UPDATE app_settings SET last_backup_error = $1, \
           last_backup_error_at = coalesce(last_backup_error_at, $2)")
        .bind(why)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// Tells the admins' open pages, and the notifications, that the backups
/// changed.
async fn announce(db: &Db, events: &crate::events::Events) {
    let admins: Vec<Uuid> = db
        .column(q("SELECT id FROM users WHERE is_admin"))
        .await
        .unwrap_or_default();
    events.send(crate::events::Change {
        topic: "backups".into(),
        client: None,
        users: admins,
    });
}

pub async fn update_settings(db: &Db, s: &BackupSettings) -> AppResult<BackupSettings> {
    if !(1..=720).contains(&s.interval_hours) {
        return Err(AppError::BadRequest("back up every 1 to 720 hours".into()));
    }
    if !(1..=365).contains(&s.keep) {
        return Err(AppError::BadRequest("keep 1 to 365 backups".into()));
    }
    db.run(
        q("UPDATE app_settings SET backup_enabled = $1, backup_interval_hours = $2, backup_keep = $3, updated_at = $4")
            .bind(s.enabled)
            .bind(s.interval_hours)
            .bind(s.keep)
            .bind(now()),
    )
    .await?;
    if let Some(check_after) = s.check_after {
        db.run(q("UPDATE app_settings SET backup_check_after = $1").bind(check_after))
            .await?;
    }
    settings(db).await
}

/// Makes a backup now, notes the time, and deletes the oldest beyond
/// `keep`. See [`run_with`] for the rest.
pub async fn run_now(db: &Db, uploads: &Path, dir: &Path) -> Result<BackupFile> {
    run_with(db, uploads, dir, &Progress::none()).await
}

/// A whole backup: it is written, checked if that is on ([`check`]), the
/// oldest beyond `keep` are deleted, and it is copied to the remote
/// storage if one is set up ([`remote`]).
///
/// An error after the file was written says so: the file is there, but
/// not all of this was done. It is also noted as the reason backups are
/// failing, whoever started this one, until a whole backup works again:
/// that is what the page and the `backup_failed` notification tell. A
/// check that fails stops it there, so nothing older is deleted, here or
/// on the remote, for a backup that can't be restored.
pub async fn run_with(
    db: &Db,
    uploads: &Path,
    dir: &Path,
    progress: &Progress,
) -> Result<BackupFile> {
    let mut file = create_with(db, uploads, dir, progress).await?;
    // The time is noted now, so the schedule doesn't make another in a
    // minute.
    db.run(q("UPDATE app_settings SET last_backup_at = $1").bind(file.created_at))
        .await?;
    match after_writing(db, dir, &mut file, progress).await {
        Ok(()) => {
            db.run(q(
                "UPDATE app_settings SET last_backup_error = NULL, last_backup_error_at = NULL",
            ))
            .await?;
            Ok(file)
        }
        Err(e) => {
            // Stopping it on purpose is nothing to be told about.
            if !progress.cancelled()
                && let Err(e) = failed(db, &format!("{e:#}")).await
            {
                tracing::warn!("could not note that the backup failed: {e}");
            }
            Err(e)
        }
    }
}

/// The steps of a backup after its file is there: see [`run_with`].
async fn after_writing(
    db: &Db,
    dir: &Path,
    file: &mut BackupFile,
    progress: &Progress,
) -> Result<()> {
    let settings = settings(db).await.map_err(|e| anyhow!("{e}"))?;
    let name = file.name.clone();
    if progress.cancelled() {
        bail!("cancelled");
    }
    // Before the first account there is nothing a restore would take:
    // such a backup is refused there, and isn't worth failing here.
    let accounts: i64 = db.scalar(q("SELECT count(*) FROM users")).await?;
    let checked = if settings.check_after != Some(false) && accounts > 0 {
        Some(check::run(db, dir, &name, None, progress).await)
    } else {
        None
    };
    if progress.cancelled() {
        bail!("cancelled");
    }
    let bad = matches!(&checked, Some(Ok(c)) if !c.ok);

    // The oldest go. After a backup that can't be restored, the newest
    // one that can stays, however many came after it.
    let keep = usize::try_from(settings.keep).unwrap_or(7);
    let spare = if bad {
        check::newest_good(db, dir).await
    } else {
        None
    };
    let removed = prune_but(dir, keep, spare.as_deref()).await?;
    if removed > 0 {
        tracing::info!("deleted {removed} old backups");
    }
    let left: Vec<String> = list(dir).await?.into_iter().map(|b| b.name).collect();
    if let Err(e) = check::forget_all_but(db, &left).await {
        tracing::warn!("could not forget the checks of deleted backups: {e}");
    }
    // A backup that failed its check stays here: it isn't copied
    // anywhere, and pushes nothing out of the remote storage.
    let unchecked = match checked {
        Some(Ok(check)) if !check.ok => bail!(
            "The backup was made ({name}), but it didn't pass its check: {}",
            check.detail.as_deref().unwrap_or("no reason given")
        ),
        Some(Ok(check)) => {
            file.check = Some(check);
            None
        }
        // The check itself couldn't run (no room for its temporary
        // database, say). That says nothing against the backup, so the
        // rest goes ahead, and it is told at the end.
        Some(Err(e)) => Some(e),
        None => None,
    };

    match remote::target(db).await {
        Ok(None) => {}
        Ok(Some(target)) => {
            let copied = remote::copy(&target, dir, &name, keep, progress).await;
            if !progress.cancelled() {
                remote::record(db, &name, copied.as_ref().map(|_| ())).await;
            }
            match copied {
                Ok(0) => tracing::info!("backup copied to {}", target.describe()),
                Ok(n) => tracing::info!(
                    "backup copied to {}, and {n} old copies deleted there",
                    target.describe()
                ),
                Err(e) => bail!(
                    "The backup was made ({name}), but copying it to the remote storage \
                     failed: {e:#}"
                ),
            }
        }
        Err(e) => {
            remote::record(db, &name, Err(&e)).await;
            bail!(
                "The backup was made ({name}), but it wasn't copied to the remote storage: {e:#}"
            );
        }
    }
    if let Some(e) = unchecked {
        bail!("The backup was made ({name}), but it couldn't be checked: {e}");
    }
    Ok(())
}

/// Checks every minute whether a backup is due, until the server shuts
/// down. A backup that's being made then isn't cut off here.
pub fn spawn_schedule(db: Db, uploads: PathBuf, dir: PathBuf, events: crate::events::Events) {
    tokio::spawn(async move {
        let closed = events.closed();
        tokio::pin!(closed);
        // The first check is a minute after startup, not during it.
        let mut tick = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_secs(60),
            Duration::from_secs(60),
        );
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = &mut closed => break,
                _ = tick.tick() => {}
            }
            let s = match settings(&db).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!("backup schedule: {e}");
                    continue;
                }
            };
            // Nothing to keep before the first account exists.
            let empty = matches!(
                db.scalar::<i64>(q("SELECT count(*) FROM users")).await,
                Ok(0)
            );
            let due = s.enabled
                && !empty
                && s.last_backup_at.is_none_or(|last| {
                    now() - last >= chrono::Duration::hours(i64::from(s.interval_hours))
                });
            if !due {
                continue;
            }
            tracing::debug!(
                "backup schedule: due (every {} h, last {:?})",
                s.interval_hours,
                s.last_backup_at
            );
            let result = run_now(&db, &uploads, &dir).await;
            crate::metrics::task("backup", result.is_ok());
            if let Err(e) = &result {
                tracing::error!("automatic backup failed: {e:#}");
                if let Err(e) = failed(&db, &format!("{e:#}")).await {
                    tracing::warn!("backup schedule: {e}");
                }
            }
            announce(&db, &events).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a save sends for the answer-only fields is dropped, as it was
    /// with `skip_deserializing`; an answer still has them.
    #[test]
    fn a_save_cannot_set_the_answer_only_fields() {
        let sent = serde_json::json!({
            "enabled": true,
            "interval_hours": 12,
            "keep": 3,
            "password_set": true,
            "last_backup_at": "2026-01-01T00:00:00Z",
            "last_error": "made up",
            "last_error_at": "2026-01-01T00:00:00Z",
        });
        let read: BackupSettings = serde_json::from_value(sent).unwrap();
        assert!(read.enabled && read.interval_hours == 12 && read.keep == 3);
        assert!(!read.password_set);
        assert!(read.last_backup_at.is_none() && read.last_error.is_none());
        assert!(read.last_error_at.is_none() && read.check_after.is_none());
        // Left out altogether is fine too.
        let short = serde_json::json!({ "enabled": false, "interval_hours": 24, "keep": 7 });
        let read: BackupSettings = serde_json::from_value(short).unwrap();
        assert!(!read.password_set);

        let answered = serde_json::to_value(BackupSettings {
            password_set: true,
            last_error: Some("disk full".into()),
            ..read
        })
        .unwrap();
        assert_eq!(answered["password_set"], true);
        assert_eq!(answered["last_error"], "disk full");
        assert!(answered["last_backup_at"].is_null());
    }
}
