use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{HumidityReading, NewHumidityReading, trim_opt},
};
use uuid::Uuid;

const COLUMNS: &str = "id, spool_id, measured_at, humidity_pct, temperature_c, note";

/// A spool's readings, newest first. A missing spool is a 404.
pub async fn list(pool: &Db, me: Uuid, spool_id: Uuid) -> AppResult<Vec<HumidityReading>> {
    super::spools::access(pool, me, spool_id).await?;
    Ok(pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM humidity_readings WHERE spool_id = $1 \
                 ORDER BY measured_at DESC, id DESC"
            ))
            .bind(spool_id),
        )
        .await?)
}

pub async fn add(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    input: NewHumidityReading,
) -> AppResult<HumidityReading> {
    super::spools::require_edit(pool, me, spool_id).await?;
    let id = new_id();
    let at = now();
    pool.run(
        q(r#"
        INSERT INTO humidity_readings
            (id, spool_id, measured_at, humidity_pct, temperature_c, note, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#)
        .bind(id)
        .bind(spool_id)
        .bind(input.measured_at.unwrap_or(at))
        .bind(input.humidity_pct)
        .bind(input.temperature_c)
        .bind(trim_opt(input.note))
        .bind(at),
    )
    .await?;
    Ok(pool
        .one(
            q(format!(
                "SELECT {COLUMNS} FROM humidity_readings WHERE id = $1"
            ))
            .bind(id),
        )
        .await?)
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let spool_id: Uuid = pool
        .scalar_opt(q("SELECT spool_id FROM humidity_readings WHERE id = $1").bind(id))
        .await?
        .ok_or(AppError::NotFound("humidity reading"))?;
    super::spools::require_edit(pool, me, spool_id).await?;
    pool.run(q("DELETE FROM humidity_readings WHERE id = $1").bind(id))
        .await?;
    Ok(())
}
