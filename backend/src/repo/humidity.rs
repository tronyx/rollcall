use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{HumidityReading, NewHumidityReading, trim_opt},
    repo::page::Page,
};
use uuid::Uuid;

const COLUMNS: &str = "id, spool_id, measured_at, humidity_pct, temperature_c, note";

/// The most readings one page returns, and how many it holds when the
/// request doesn't say.
pub const MAX_PAGE: i64 = 1000;
pub const DEFAULT_PAGE: i64 = 200;

/// A page of a spool's readings, newest first, with the cursor for the
/// older ones and how many there are in all. A missing spool is a 404.
pub async fn list(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    limit: Option<i64>,
    cursor: Option<&str>,
) -> AppResult<Page<HumidityReading>> {
    super::spools::access(pool, me, spool_id).await?;
    let limit = super::page::size(limit, DEFAULT_PAGE, MAX_PAGE);
    let after = match cursor.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(super::page::parse_time_id(c)?),
        None => None,
    };
    let mut items: Vec<HumidityReading> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM humidity_readings WHERE spool_id = $1 \
                 AND ($2 IS NULL OR measured_at < $2 OR (measured_at = $2 AND id < $3)) \
                 ORDER BY measured_at DESC, id DESC LIMIT $4"
            ))
            .bind(spool_id)
            .bind(after.map(|a| a.0))
            .bind(after.map(|a| a.1))
            // One more than the page, to learn whether another follows.
            .bind(limit + 1),
        )
        .await?;
    let more = super::page::cut(&mut items, limit);
    let next_cursor = match (more, items.last()) {
        (true, Some(last)) => Some(super::page::time_id(last.measured_at, last.id)),
        _ => None,
    };
    let total: i64 = pool
        .scalar(q("SELECT count(*) FROM humidity_readings WHERE spool_id = $1").bind(spool_id))
        .await?;
    Ok(Page {
        items,
        next_cursor,
        total: Some(total),
    })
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
