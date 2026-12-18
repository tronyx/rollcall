//! How much room an account's uploads take: the photos of its spools,
//! filaments, equipment, prints, printers and dryers, and the model files it uploaded. The admin may
//! cap it for every account; with no cap there is nothing to check.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::StorageUse,
};
use uuid::Uuid;

const MB: i64 = 1024 * 1024;
/// The largest cap that can be set: a terabyte.
pub const MAX_QUOTA_MB: i32 = 1024 * 1024;

/// The cap for each account in megabytes, or none.
pub async fn quota_mb(pool: &Db) -> AppResult<Option<i32>> {
    Ok(pool
        .scalar(q("SELECT storage_quota_mb FROM app_settings"))
        .await?)
}

pub async fn set_quota_mb(pool: &Db, mb: Option<i32>) -> AppResult<()> {
    if mb.is_some_and(|mb| !(1..=MAX_QUOTA_MB).contains(&mb)) {
        return Err(AppError::BadRequest(format!(
            "the storage limit is 1 to {MAX_QUOTA_MB} MB, or nothing for no limit"
        )));
    }
    pool.run(
        q("UPDATE app_settings SET storage_quota_mb = $1, updated_at = $2")
            .bind(mb)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// The bytes this account's uploads take. Added up here, since the three
/// databases don't agree on the type of a SUM. Files read from the library
/// folder aren't uploads and don't count, and neither do model pictures.
pub async fn used(pool: &Db, account: Uuid) -> AppResult<i64> {
    let photos: Vec<i32> = pool
        .column(
            q(r#"
            SELECT p.size_bytes FROM photos p
            LEFT JOIN spools s ON s.id = p.spool_id
            LEFT JOIN filaments f ON f.id = p.filament_id
            LEFT JOIN equipment e ON e.id = p.equipment_id
            LEFT JOIN prints pr ON pr.id = p.print_id
            LEFT JOIN printers pt ON pt.id = p.printer_id
            LEFT JOIN dryers d ON d.id = p.dryer_id
            WHERE s.owner_id = $1 OR f.owner_id = $1 OR e.owner_id = $1 OR pr.owner_id = $1
               OR pt.owner_id = $1 OR d.owner_id = $1
            "#)
            .bind(account),
        )
        .await?;
    let models: Vec<i64> = pool
        .column(
            q(r#"
            SELECT f.size_bytes FROM model_files f
            JOIN models m ON m.id = f.model_id
            WHERE m.owner_id = $1 AND f.source = 'upload'
            "#)
            .bind(account),
        )
        .await?;
    Ok(photos.into_iter().map(i64::from).sum::<i64>() + models.into_iter().sum::<i64>())
}

/// What the account uses and what it may use, for Settings.
pub async fn usage(pool: &Db, account: Uuid) -> AppResult<StorageUse> {
    Ok(StorageUse {
        used_bytes: used(pool, account).await?,
        quota_bytes: quota_mb(pool).await?.map(|mb| i64::from(mb) * MB),
    })
}

/// How many more bytes the account may upload: `None` with no cap.
pub async fn room(pool: &Db, account: Uuid) -> AppResult<Option<u64>> {
    let Some(mb) = quota_mb(pool).await? else {
        return Ok(None);
    };
    let left = i64::from(mb) * MB - used(pool, account).await?;
    Ok(Some(u64::try_from(left).unwrap_or(0)))
}

/// The answer to an upload that doesn't fit.
pub fn full(mine: bool) -> AppError {
    AppError::TooLarge(if mine {
        "That doesn't fit in the storage this server gives each account. \
         Delete photos or model files you no longer need, or ask the admin for more room."
            .into()
    } else {
        "That doesn't fit in the storage its owner has left on this server.".into()
    })
}

/// Refuses `adding` more bytes when `room` has no place for them.
pub fn fits(room: Option<u64>, adding: u64, mine: bool) -> AppResult<()> {
    match room {
        Some(left) if adding > left => Err(full(mine)),
        _ => Ok(()),
    }
}
