//! What Settings › Logging saves: how often a new log file starts and how
//! many are kept. The level picked there isn't saved: it lasts a day, or
//! until Rollcall restarts.

use crate::{
    db::{Db, now, q},
    error::AppResult,
    logging::LogRotation,
};

#[derive(sqlx::FromRow)]
struct Saved {
    log_rotation: Option<String>,
    log_keep: Option<i32>,
}

/// The rotation and number of files kept, each None when it isn't saved.
pub async fn saved(pool: &Db) -> AppResult<(Option<LogRotation>, Option<u32>)> {
    let row: Saved = pool
        .one(q("SELECT log_rotation, log_keep FROM app_settings"))
        .await?;
    Ok((
        row.log_rotation.as_deref().and_then(LogRotation::parse),
        row.log_keep
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0),
    ))
}

pub async fn save(pool: &Db, rotation: Option<LogRotation>, keep: Option<u32>) -> AppResult<()> {
    pool.run(
        q("UPDATE app_settings SET log_rotation = $1, log_keep = $2, updated_at = $3")
            .bind(rotation.map(LogRotation::as_str))
            .bind(keep.map(|n| n as i32))
            .bind(now()),
    )
    .await?;
    Ok(())
}
