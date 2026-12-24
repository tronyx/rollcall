//! Settings › Data kept: how long the activity feed and full humidity
//! history are kept, and the daily clean-up that applies it. Both keep
//! everything until an admin picks a limit.

use crate::{
    db::{Db, now, q},
    error::AppResult,
    models::SpoolStatus,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use uuid::Uuid;

/// The longest limit, in days: 100 years.
pub const MAX_DAYS: u32 = 36_500;
/// The most rows one statement deletes, so no run holds a long lock.
const BATCH: usize = 500;
/// How often the clean-up runs, and how long after start-up it first does.
const EVERY: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
const FIRST: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How long before a clean-up a reading may have been put in and still not
/// be seen by it, in a write that hadn't finished: the next one reads it.
const LATE_MINUTES: i64 = 10;

/// What Settings › Data kept saves, for the whole server.
#[derive(Debug, Clone, Copy, Default, Serialize, utoipa::ToSchema)]
pub struct RetentionSettings {
    /// Days of activity to keep; null keeps all of it. Each spool keeps its
    /// newest entry, and a drying spool the one that says when it began.
    pub activity_keep_days: Option<u32>,
    /// Days of humidity readings to keep in full; null keeps all of them.
    /// Older readings are thinned to the last of each day for each spool
    /// and each location.
    pub humidity_full_days: Option<u32>,
}

/// A change to Settings › Data kept.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateRetentionSettings {
    /// Left out, it stays; null keeps all activity.
    #[serde(default, deserialize_with = "crate::models::present")]
    #[schema(value_type = Option<u32>, minimum = 1, maximum = 36500)]
    pub activity_keep_days: Option<Option<i64>>,
    /// Left out, it stays; null keeps every humidity reading.
    #[serde(default, deserialize_with = "crate::models::present")]
    #[schema(value_type = Option<u32>, minimum = 1, maximum = 36500)]
    pub humidity_full_days: Option<Option<i64>>,
}

#[derive(sqlx::FromRow)]
struct Saved {
    activity_keep_days: Option<i32>,
    humidity_full_days: Option<i32>,
}

/// A saved number of days, or None for one that isn't a limit.
fn days(n: Option<i32>) -> Option<u32> {
    n.and_then(|n| u32::try_from(n).ok())
        .filter(|n| (1..=MAX_DAYS).contains(n))
}

pub async fn settings(pool: &Db) -> AppResult<RetentionSettings> {
    let row: Saved = pool
        .one(q(
            "SELECT activity_keep_days, humidity_full_days FROM app_settings",
        ))
        .await?;
    Ok(RetentionSettings {
        activity_keep_days: days(row.activity_keep_days),
        humidity_full_days: days(row.humidity_full_days),
    })
}

pub async fn save(pool: &Db, s: RetentionSettings) -> AppResult<()> {
    pool.run(
        q("UPDATE app_settings SET activity_keep_days = $1, humidity_full_days = $2, updated_at = $3")
            .bind(s.activity_keep_days.map(|n| n as i32))
            .bind(s.humidity_full_days.map(|n| n as i32))
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// What one clean-up removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cleaned {
    pub activity: u64,
    pub humidity: u64,
    /// How many humidity readings it read to thin them: after the first
    /// run, only what's new since the one before.
    pub humidity_read: u64,
}

/// Applies the saved limits as they stand at `now`. It waits while a
/// backup or a restore is running, and holds the next one off until it's
/// done, so it never deletes rows a restore is putting back.
pub async fn clean_up(pool: &Db, now: DateTime<Utc>) -> AppResult<Cleaned> {
    let _busy = crate::backup::exclusive().await;
    let s = settings(pool).await?;
    let mut done = Cleaned::default();
    // Each goes ahead when the other fails, so one stuck table doesn't stop
    // the other's clean-up; the first error is the one returned.
    let mut failed = None;
    if let Some(n) = s.activity_keep_days {
        match old_activity(pool, now - Duration::days(i64::from(n))).await {
            Ok(gone) => done.activity = gone,
            Err(e) => failed = Some(e),
        }
    }
    if let Some(n) = s.humidity_full_days {
        match thin_humidity(pool, now - Duration::days(i64::from(n)), now).await {
            Ok((gone, read)) => (done.humidity, done.humidity_read) = (gone, read),
            Err(e) => {
                if let Some(first) = &failed {
                    tracing::warn!("cleaning up old activity: {first}");
                }
                failed = Some(e);
            }
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// Deletes these rows of `table`, a batch at a time.
async fn delete(pool: &Db, table: &str, ids: &[Uuid]) -> AppResult<u64> {
    let mut gone = 0;
    for batch in ids.chunks(BATCH) {
        let marks: Vec<String> = (1..=batch.len()).map(|i| format!("${i}")).collect();
        let mut query = q(format!(
            "DELETE FROM {table} WHERE id IN ({})",
            marks.join(", ")
        ));
        for id in batch {
            query = query.bind(*id);
        }
        gone += pool.run(query).await?;
    }
    Ok(gone)
}

/// Deletes activity from before `limit`, except each spool's newest entry
/// and, for a drying spool, the one that says when it began drying
/// (`activity::status_since` reads it).
async fn old_activity(pool: &Db, limit: DateTime<Utc>) -> AppResult<u64> {
    let mut keep: HashSet<Uuid> = HashSet::new();
    // Spools whose entries are all old: their newest stays.
    let quiet: Vec<(Uuid,)> = pool
        .all(
            q("SELECT spool_id FROM activity WHERE spool_id IS NOT NULL \
               GROUP BY spool_id HAVING max(created_at) < $1")
            .bind(limit),
        )
        .await?;
    for (spool,) in quiet {
        let newest: Option<(Uuid,)> = pool
            .opt(
                q("SELECT id FROM activity WHERE spool_id = $1 \
                   ORDER BY created_at DESC, id DESC LIMIT 1")
                .bind(spool),
            )
            .await?;
        keep.extend(newest.map(|(id,)| id));
    }
    let drying: Vec<(Uuid,)> = pool
        .all(q("SELECT id FROM spools WHERE status = $1").bind(SpoolStatus::Drying.as_str()))
        .await?;
    for (spool,) in drying {
        let changes: Vec<(Uuid, Option<String>)> = pool
            .all(
                q("SELECT id, detail FROM activity \
                   WHERE spool_id = $1 AND action = $2 AND detail LIKE $3 \
                   ORDER BY created_at DESC, id DESC")
                .bind(spool)
                .bind(super::activity::Action::Changed.as_str())
                .bind("%drying%"),
            )
            .await?;
        keep.extend(
            changes
                .into_iter()
                .find(|(_, detail)| {
                    super::activity::says_status(detail.as_deref(), SpoolStatus::Drying)
                })
                .map(|(id, _)| id),
        );
    }

    let mut gone = 0;
    let mut after: Option<Uuid> = None;
    loop {
        let page: Vec<(Uuid,)> = pool
            .all(
                q(
                    "SELECT id FROM activity WHERE created_at < $1 AND ($2 IS NULL OR id > $2) \
                   ORDER BY id LIMIT $3",
                )
                .bind(limit)
                .bind(after)
                .bind(BATCH as i64),
            )
            .await?;
        let Some((last,)) = page.last().copied() else {
            break;
        };
        after = Some(last);
        let ids: Vec<Uuid> = page
            .into_iter()
            .map(|(id,)| id)
            .filter(|id| !keep.contains(id))
            .collect();
        gone += delete(pool, "activity", &ids).await?;
    }
    Ok(gone)
}

/// How far the humidity thinning has got: every reading measured before
/// `before` is thinned, as of the run at `at`. With `before` empty, `at`
/// is when the mark was last forgotten (if ever), and the next run reads
/// every reading.
#[derive(sqlx::FromRow)]
struct Thinned {
    humidity_thinned_before: Option<DateTime<Utc>>,
    humidity_thinned_at: Option<DateTime<Utc>>,
}

/// Thins humidity readings from before `limit` to the last of each day
/// (UTC) for each spool and each location. These are real readings, not
/// averages, and the newest of each spool and location always stays. The
/// first run reads them all; after it, a run reads only the days with
/// something new, which keeps the same readings as reading them all.
/// Answers how many it deleted and how many it read.
async fn thin_humidity(
    pool: &Db,
    limit: DateTime<Utc>,
    now: DateTime<Utc>,
) -> AppResult<(u64, u64)> {
    let mark: Thinned = pool
        .one(q(
            "SELECT humidity_thinned_before, humidity_thinned_at FROM app_settings",
        ))
        .await?;
    let done = match (mark.humidity_thinned_before, mark.humidity_thinned_at) {
        (Some(before), Some(at)) => {
            thin_new(pool, limit, before, at - Duration::minutes(LATE_MINUTES)).await?
        }
        _ => thin_all(pool, limit).await?,
    };
    save_thinning_mark(pool, mark.humidity_thinned_at, limit, now).await?;
    Ok(done)
}

/// Saves how far a thinning run got, `limit` as of `now`, unless the mark
/// changed since the run read it as `seen` (a merge or a restore forgot it
/// meanwhile, for readings the run may have missed): then the next run
/// goes through every reading. Answers whether it saved.
///
/// This run's limit, even when an earlier one reached further back: a
/// reading put in later between the two is then read once the limit
/// passes its day.
#[doc(hidden)]
pub async fn save_thinning_mark(
    pool: &Db,
    seen: Option<DateTime<Utc>>,
    limit: DateTime<Utc>,
    now: DateTime<Utc>,
) -> AppResult<bool> {
    let set = "UPDATE app_settings SET humidity_thinned_before = $1, humidity_thinned_at = $2";
    let saved = match seen {
        Some(seen) => {
            pool.run(
                q(format!("{set} WHERE humidity_thinned_at = $3"))
                    .bind(limit)
                    .bind(now)
                    .bind(seen),
            )
            .await?
        }
        None => {
            pool.run(
                q(format!("{set} WHERE humidity_thinned_at IS NULL"))
                    .bind(limit)
                    .bind(now),
            )
            .await?
        }
    };
    Ok(saved > 0)
}

/// Forgets how far the humidity thinning has got, in `tx`: for a change
/// that leaves thinned days with more than one reading, such as a restore
/// or merging spools. The next clean-up goes through every reading. The
/// time it forgot stays as `humidity_thinned_at`, so a run that read the
/// mark before doesn't save it back (see [`save_thinning_mark`]).
pub(crate) async fn forget_thinning(tx: &mut crate::db::Tx) -> AppResult<()> {
    tx.run(
        q("UPDATE app_settings SET humidity_thinned_before = NULL, humidity_thinned_at = $1")
            .bind(crate::db::now()),
    )
    .await?;
    Ok(())
}

/// A reading that may leave its day with more than one: its id, spool,
/// location and when it was measured.
type Candidate = (Uuid, Option<Uuid>, Option<Uuid>, DateTime<Utc>);

/// Thins only the days, for each spool and location, with a reading that
/// could leave more than one: measured before `limit` but not before
/// `before` (it's grown older than the limit since the last run), or put
/// in since `since`, whenever it was measured. Every other day was left
/// with one reading by an earlier run, and nothing has been added to it.
async fn thin_new(
    pool: &Db,
    limit: DateTime<Utc>,
    before: DateTime<Utc>,
    since: DateTime<Utc>,
) -> AppResult<(u64, u64)> {
    // A page at a time, by id, so a long span (a limit made much shorter)
    // isn't read into memory at once: only the days it touches are kept.
    let mut read = 0;
    let mut days: BTreeSet<(&str, Uuid, NaiveDate)> = BTreeSet::new();
    let mut after: Option<Uuid> = None;
    loop {
        let page: Vec<Candidate> = pool
            .all(
                q(
                    "SELECT id, spool_id, location_id, measured_at FROM humidity_readings \
                   WHERE measured_at < $1 AND (measured_at >= $2 OR created_at >= $3) \
                     AND ($4 IS NULL OR id > $4) \
                   ORDER BY id LIMIT $5",
                )
                .bind(limit)
                .bind(before)
                .bind(since)
                .bind(after)
                .bind(BATCH as i64),
            )
            .await?;
        let Some(last) = page.last().map(|r| r.0) else {
            break;
        };
        after = Some(last);
        read += page.len() as u64;
        days.extend(page.into_iter().filter_map(|(_, spool, location, at)| {
            match (spool, location) {
                (Some(spool), _) => Some(("spool_id", spool, at.date_naive())),
                (None, Some(location)) => Some(("location_id", location, at.date_naive())),
                (None, None) => None,
            }
        }));
    }
    let mut gone = 0;
    for (column, id, day) in days {
        let start = day.and_time(chrono::NaiveTime::MIN).and_utc();
        let end = (start + Duration::days(1)).min(limit);
        // Newest first: the first is the day's last, which stays.
        let readings: Vec<(Uuid,)> = pool
            .all(
                q(format!(
                    "SELECT id FROM humidity_readings \
                     WHERE {column} = $1 AND measured_at >= $2 AND measured_at < $3 \
                     ORDER BY measured_at DESC, id DESC"
                ))
                .bind(id)
                .bind(start)
                .bind(end),
            )
            .await?;
        read += readings.len() as u64;
        let extra: Vec<Uuid> = readings.into_iter().skip(1).map(|(r,)| r).collect();
        gone += delete(pool, "humidity_readings", &extra).await?;
    }
    Ok((gone, read))
}

/// Thins every reading from before `limit`, as `thin_humidity` says.
async fn thin_all(pool: &Db, limit: DateTime<Utc>) -> AppResult<(u64, u64)> {
    let targets: Vec<(Option<Uuid>, Option<Uuid>)> = pool
        .all(
            q("SELECT DISTINCT spool_id, location_id FROM humidity_readings WHERE measured_at < $1")
                .bind(limit),
        )
        .await?;
    let mut gone = 0;
    let mut read = 0;
    for target in targets {
        let (column, id) = match target {
            (Some(spool), _) => ("spool_id", spool),
            (None, Some(location)) => ("location_id", location),
            (None, None) => continue,
        };
        // Newest first, so the first reading of each day is its last.
        let mut day: Option<NaiveDate> = None;
        let mut from: Option<(DateTime<Utc>, Uuid)> = None;
        loop {
            let query = match from {
                None => q(format!(
                    "SELECT id, measured_at FROM humidity_readings \
                     WHERE {column} = $1 AND measured_at < $2 \
                     ORDER BY measured_at DESC, id DESC LIMIT $3"
                ))
                .bind(id)
                .bind(limit)
                .bind(BATCH as i64),
                Some((at, last)) => q(format!(
                    "SELECT id, measured_at FROM humidity_readings \
                     WHERE {column} = $1 \
                       AND (measured_at < $2 OR (measured_at = $2 AND id < $3)) \
                     ORDER BY measured_at DESC, id DESC LIMIT $4"
                ))
                .bind(id)
                .bind(at)
                .bind(last)
                .bind(BATCH as i64),
            };
            let page: Vec<(Uuid, DateTime<Utc>)> = pool.all(query).await?;
            // Only readings past the last page's, so none is read twice
            // however the database compares the times.
            let page: Vec<(Uuid, DateTime<Utc>)> = page
                .into_iter()
                .filter(|(reading, at)| from.is_none_or(|f| (*at, *reading) < f))
                .collect();
            let Some(last) = page.last().copied() else {
                break;
            };
            read += page.len() as u64;
            from = Some((last.1, last.0));
            let mut extra = Vec::new();
            for (reading, at) in page {
                let d = at.date_naive();
                if day == Some(d) {
                    extra.push(reading);
                } else {
                    day = Some(d);
                }
            }
            gone += delete(pool, "humidity_readings", &extra).await?;
        }
    }
    Ok((gone, read))
}

/// Runs the clean-up a few minutes after start-up, then once a day.
pub fn spawn(pool: Db, events: &crate::events::Events) {
    events.spawn(async move {
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + FIRST, EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match clean_up(&pool, now()).await {
                Ok(Cleaned {
                    activity: 0,
                    humidity: 0,
                    ..
                }) => {}
                Ok(done) => tracing::info!(
                    "data kept: removed {} activity entries and {} humidity readings",
                    done.activity,
                    done.humidity
                ),
                Err(e) => tracing::warn!("data kept: the clean-up failed: {e}"),
            }
        }
    });
}
