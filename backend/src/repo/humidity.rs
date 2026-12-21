//! Humidity readings: for one spool, or for a location and so for the
//! spools kept in it and in the locations inside it.

use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{HumidityReading, LocationHumidity, NewHumidityReading, trim_opt},
    repo::page::Page,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::HashMap;
use uuid::Uuid;

const SELECT: &str = "SELECT h.id, h.spool_id, h.location_id, l.name AS location_name, \
     h.measured_at, h.humidity_pct, h.temperature_c, h.note \
     FROM humidity_readings h LEFT JOIN locations l ON l.id = h.location_id";

/// The most of a location's readings a spool's list or a location's own
/// takes: a sensor adds one every half hour or so.
const LOCATION_READINGS: i64 = 200;
/// The readings a location's trend line is drawn from.
const TREND: i64 = 30;
/// The deepest a location sits inside others (`repo::lookups`).
const MAX_DEPTH: usize = 8;

/// A location and the ones it sits in, nearest first.
pub fn chain(parents: &HashMap<Uuid, Option<Uuid>>, location: Uuid) -> Vec<Uuid> {
    let mut out = vec![location];
    let mut at = parents.get(&location).copied().flatten();
    while let Some(p) = at {
        if out.len() > MAX_DEPTH || out.contains(&p) {
            break;
        }
        out.push(p);
        at = parents.get(&p).copied().flatten();
    }
    out
}

/// An account's locations, each with the one it sits in.
pub async fn parents(pool: &Db, owner: Uuid) -> AppResult<HashMap<Uuid, Option<Uuid>>> {
    let rows: Vec<(Uuid, Option<Uuid>)> = pool
        .all(q("SELECT id, parent_id FROM locations WHERE owner_id = $1").bind(owner))
        .await?;
    Ok(rows.into_iter().collect())
}

/// The location whose readings go for a spool kept in `location`: that
/// one, or the nearest it sits in that has any.
async fn measured_place(pool: &Db, owner: Uuid, location: Uuid) -> AppResult<Option<Uuid>> {
    let parents = parents(pool, owner).await?;
    for place in chain(&parents, location) {
        let any: bool = pool
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM humidity_readings WHERE location_id = $1)")
                    .bind(place),
            )
            .await?;
        if any {
            return Ok(Some(place));
        }
    }
    Ok(None)
}

async fn of_location(pool: &Db, location: Uuid, limit: i64) -> AppResult<Vec<HumidityReading>> {
    Ok(pool
        .all(
            q(format!(
                "{SELECT} WHERE h.location_id = $1 ORDER BY h.measured_at DESC, h.id DESC LIMIT $2"
            ))
            .bind(location)
            .bind(limit),
        )
        .await?)
}

/// The most readings one page returns, and how many it holds when the
/// request doesn't say.
pub const MAX_PAGE: i64 = 1000;
pub const DEFAULT_PAGE: i64 = 200;

/// A page of a spool's readings, newest first: its own, and those of the
/// place it is kept in now, unless it's loaded in a printer. With the
/// cursor for the older ones and how many there are in all. A missing spool is a 404.
pub async fn list(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    limit: Option<i64>,
    cursor: Option<&str>,
) -> AppResult<Page<HumidityReading>> {
    let (_, owner) = super::spools::access(pool, me, spool_id).await?;
    let limit = super::page::size(limit, DEFAULT_PAGE, MAX_PAGE);
    let after = match cursor.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(super::page::parse_time_id(c)?),
        None => None,
    };
    // A spool whose every roll is loaded in a printer isn't at its
    // location, so that place's readings aren't its.
    let location: Option<Uuid> = pool
        .scalar_opt::<Option<Uuid>>(
            q(format!(
                "SELECT s.location_id FROM spools s WHERE s.id = $1 AND {}",
                super::spools::at_its_location()
            ))
            .bind(spool_id),
        )
        .await?
        .flatten();
    let place = match location {
        Some(location) => measured_place(pool, owner, location).await?,
        None => None,
    };
    // The spool's own readings, and its place's when it has one.
    let mut items: Vec<HumidityReading> = match place {
        Some(place) => {
            pool.all(
                q(format!(
                    "{SELECT} WHERE (h.spool_id = $1 OR h.location_id = $2) \
                     AND ($3 IS NULL OR h.measured_at < $3 OR (h.measured_at = $3 AND h.id < $4)) \
                     ORDER BY h.measured_at DESC, h.id DESC LIMIT $5"
                ))
                .bind(spool_id)
                .bind(place)
                .bind(after.map(|a| a.0))
                .bind(after.map(|a| a.1))
                // One more than the page, to learn whether another follows.
                .bind(limit + 1),
            )
            .await?
        }
        None => {
            pool.all(
                q(format!(
                    "{SELECT} WHERE h.spool_id = $1 \
                     AND ($2 IS NULL OR h.measured_at < $2 OR (h.measured_at = $2 AND h.id < $3)) \
                     ORDER BY h.measured_at DESC, h.id DESC LIMIT $4"
                ))
                .bind(spool_id)
                .bind(after.map(|a| a.0))
                .bind(after.map(|a| a.1))
                .bind(limit + 1),
            )
            .await?
        }
    };
    let more = super::page::cut(&mut items, limit);
    let next_cursor = match (more, items.last()) {
        (true, Some(last)) => Some(super::page::time_id(last.measured_at, last.id)),
        _ => None,
    };
    let total: i64 = match place {
        Some(place) => {
            pool.scalar(
                q("SELECT count(*) FROM humidity_readings \
                   WHERE spool_id = $1 OR location_id = $2")
                .bind(spool_id)
                .bind(place),
            )
            .await?
        }
        None => {
            pool.scalar(
                q("SELECT count(*) FROM humidity_readings WHERE spool_id = $1").bind(spool_id),
            )
            .await?
        }
    };
    Ok(Page {
        items,
        next_cursor,
        total: Some(total),
    })
}

/// A location's readings, newest first. One you can't see is a 404.
pub async fn list_for_location(
    pool: &Db,
    me: Uuid,
    location_id: Uuid,
) -> AppResult<Vec<HumidityReading>> {
    super::lookups::get_location(pool, me, location_id).await?;
    of_location(pool, location_id, LOCATION_READINGS).await
}

/// How humid each location you can see is, for the ones with a reading.
pub async fn by_location(pool: &Db, me: Uuid) -> AppResult<Vec<LocationHumidity>> {
    let measured: Vec<Uuid> = pool
        .column(
            q(r#"
        SELECT l.id FROM locations l
        LEFT JOIN location_shares ls ON ls.location_id = l.id AND ls.user_id = $1
        WHERE (l.owner_id = $1 OR ls.user_id IS NOT NULL)
          AND EXISTS (SELECT 1 FROM humidity_readings h WHERE h.location_id = l.id)
        "#)
            .bind(me),
        )
        .await?;
    let mut out = Vec::with_capacity(measured.len());
    for location_id in measured {
        let readings = of_location(pool, location_id, TREND).await?;
        let Some(latest) = readings.first() else {
            continue;
        };
        out.push(LocationHumidity {
            location_id,
            humidity_pct: latest.humidity_pct,
            temperature_c: latest.temperature_c,
            measured_at: latest.measured_at,
            trend: readings.iter().rev().map(|r| r.humidity_pct).collect(),
        });
    }
    Ok(out)
}

async fn insert(
    pool: &Db,
    spool_id: Option<Uuid>,
    location_id: Option<Uuid>,
    input: NewHumidityReading,
) -> AppResult<HumidityReading> {
    let id = new_id();
    let at = now();
    pool.run(
        q(r#"
        INSERT INTO humidity_readings
            (id, spool_id, location_id, measured_at, humidity_pct, temperature_c, note, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#)
        .bind(id)
        .bind(spool_id)
        .bind(location_id)
        .bind(input.measured_at.unwrap_or(at))
        .bind(input.humidity_pct)
        .bind(input.temperature_c)
        .bind(trim_opt(input.note))
        .bind(at),
    )
    .await?;
    Ok(pool
        .one(q(format!("{SELECT} WHERE h.id = $1")).bind(id))
        .await?)
}

pub async fn add(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    input: NewHumidityReading,
) -> AppResult<HumidityReading> {
    super::spools::require_edit(pool, me, spool_id).await?;
    insert(pool, Some(spool_id), None, input).await
}

/// A reading for a location: yours, or one shared with you to edit.
pub async fn add_for_location(
    pool: &Db,
    me: Uuid,
    location_id: Uuid,
    input: NewHumidityReading,
) -> AppResult<HumidityReading> {
    if super::lookups::editable_location_owner(pool, me, location_id)
        .await
        .is_err()
    {
        return Err(AppError::NotFound("location"));
    }
    insert(pool, None, Some(location_id), input).await
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let (spool_id, location_id): (Option<Uuid>, Option<Uuid>) = pool
        .opt(q("SELECT spool_id, location_id FROM humidity_readings WHERE id = $1").bind(id))
        .await?
        .ok_or(AppError::NotFound("humidity reading"))?;
    match (spool_id, location_id) {
        (Some(spool), _) => {
            super::spools::require_edit(pool, me, spool).await?;
        }
        (None, Some(location)) => {
            if super::lookups::editable_location_owner(pool, me, location)
                .await
                .is_err()
            {
                return Err(AppError::NotFound("humidity reading"));
            }
        }
        (None, None) => return Err(AppError::NotFound("humidity reading")),
    }
    pool.run(q("DELETE FROM humidity_readings WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// The newest reading since `since` of each of an account's locations,
/// with the location's name.
pub async fn latest_by_location(
    pool: &Db,
    owner: Uuid,
    since: DateTime<Utc>,
) -> AppResult<HashMap<Uuid, (String, Decimal)>> {
    let rows: Vec<(Uuid, String, crate::db::Dec)> = pool
        .all(
            q(r#"
            SELECT h.location_id, l.name, h.humidity_pct
            FROM humidity_readings h
            JOIN locations l ON l.id = h.location_id
            WHERE l.owner_id = $1 AND h.measured_at >= $2
            ORDER BY h.measured_at, h.id
            "#)
            .bind(owner)
            .bind(since),
        )
        .await?;
    // In time order, so the last of each location stays.
    Ok(rows
        .into_iter()
        .map(|(id, name, pct)| (id, (name, pct.0)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_followed_outwards() {
        let (shelf, ams, slot, alone) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let parents: HashMap<Uuid, Option<Uuid>> = [
            (shelf, None),
            (ams, Some(shelf)),
            (slot, Some(ams)),
            (alone, None),
        ]
        .into_iter()
        .collect();
        assert_eq!(chain(&parents, slot), vec![slot, ams, shelf]);
        assert_eq!(chain(&parents, alone), vec![alone]);
        // Someone else's location isn't in the map: just itself.
        assert_eq!(
            chain(&parents, Uuid::from_u128(9)),
            vec![Uuid::from_u128(9)]
        );
        // A loop in the data ends.
        let looped: HashMap<Uuid, Option<Uuid>> = [(shelf, Some(ams)), (ams, Some(shelf))]
            .into_iter()
            .collect();
        assert_eq!(chain(&looped, shelf), vec![shelf, ams]);
    }
}
