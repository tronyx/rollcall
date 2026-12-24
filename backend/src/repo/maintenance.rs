//! Maintenance per printer: tasks that come round every so many print hours
//! or days, whichever comes first, and a log of what was done. A task's
//! counters start at its newest log entry, or when it was added. Resetting
//! a part's wear (`wear::reset`) writes a log entry too, so replacements
//! keep a history.

use super::prints::PRINTED_AT;
use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::trim_opt,
};
use chrono::{DateTime, Duration, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// The most an interval can be: a hundred years.
const MAX_HOURS: i32 = 876_000;
const MAX_DAYS: i32 = 36_500;
const MAX_NAME: usize = 200;
const MAX_NOTE: usize = 2000;
/// How many log entries a printer's log gives back, newest first.
const LOG_LIMIT: i64 = 500;

/// A job that comes round on a printer, and how close it is.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MaintenanceTask {
    pub id: Uuid,
    pub printer_id: Uuid,
    pub printer_name: String,
    /// "Lubricate the Z rods".
    pub name: String,
    /// Every so many print hours. At least one of the two is set.
    pub every_hours: Option<i32>,
    /// Every so many days.
    pub every_days: Option<i32>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    /// The newest log entry for it. None: never done, so it counts from
    /// `created_at`.
    #[sqlx(skip)]
    pub last_done_at: Option<DateTime<Utc>>,
    /// The print hours the printer logged since then.
    #[sqlx(skip)]
    pub hours_since: Decimal,
    /// Whole days since then.
    #[sqlx(skip)]
    pub days_since: i64,
    /// An interval is reached.
    #[sqlx(skip)]
    pub due: bool,
    /// Not due yet, but 90% of an interval is gone.
    #[sqlx(skip)]
    pub due_soon: bool,
    /// Which, in words: "212 of 200 h".
    #[sqlx(skip)]
    pub due_reason: Option<String>,
}

/// `POST /api/printers/{id}/maintenance/tasks` and its `PUT`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveMaintenanceTask {
    pub name: String,
    #[serde(default)]
    pub every_hours: Option<i32>,
    #[serde(default)]
    pub every_days: Option<i32>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// One thing done on a printer.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MaintenanceEntry {
    pub id: Uuid,
    pub printer_id: Uuid,
    /// The task it was, if any.
    pub task_id: Option<Uuid>,
    pub task_name: Option<String>,
    /// The part that was replaced, when its wear was reset.
    pub equipment_id: Option<Uuid>,
    pub equipment_name: Option<String>,
    pub done_at: DateTime<Utc>,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `POST /api/printers/{id}/maintenance/log`: work done, in a note, or one
/// of the printer's tasks.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct NewMaintenanceEntry {
    /// "Replaced the belt". Needed when there's no task.
    #[serde(default)]
    pub note: Option<String>,
    /// When it was done. Empty: now.
    #[serde(default)]
    pub done_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub task_id: Option<Uuid>,
}

/// `POST /api/maintenance/tasks/{id}/done`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct MaintenanceDone {
    #[serde(default)]
    pub note: Option<String>,
    /// When it was done. Empty: now.
    #[serde(default)]
    pub done_at: Option<DateTime<Utc>>,
}

/// Whether a task is due or nearly, from the hours and time since it was
/// last done: due at its interval, due soon at 90% of it.
fn status(
    every_hours: Option<i32>,
    every_days: Option<i32>,
    hours: Decimal,
    elapsed: Duration,
) -> (bool, bool, Option<String>) {
    let mut reasons = Vec::new();
    let mut soon = false;
    if let Some(every) = every_hours {
        let every = Decimal::from(every);
        if hours >= every {
            reasons.push(format!("{} of {every} h", hours.round_dp(0).normalize()));
        } else if hours * Decimal::TEN >= every * Decimal::from(9) {
            soon = true;
        }
    }
    if let Some(every) = every_days {
        let secs = elapsed.num_seconds();
        let limit = i64::from(every) * 86_400;
        if secs >= limit {
            reasons.push(format!("{} of {every} days", elapsed.num_days()));
        } else if secs * 10 >= limit * 9 {
            soon = true;
        }
    }
    let due = !reasons.is_empty();
    (due, soon && !due, due.then(|| reasons.join(", ")))
}

async fn printer_is_mine(pool: &Db, me: Uuid, printer: Uuid) -> AppResult<()> {
    let mine: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM printers WHERE id = $1 AND owner_id = $2)")
                .bind(printer)
                .bind(me),
        )
        .await?;
    if !mine {
        return Err(AppError::NotFound("printer"));
    }
    Ok(())
}

const TASK_SELECT: &str = "SELECT t.id, t.printer_id, p.name AS printer_name, t.name, \
        t.every_hours, t.every_days, t.notes, t.created_at \
     FROM maintenance_tasks t JOIN printers p ON p.id = t.printer_id";

/// Fills in how far along each task is.
async fn with_status(
    pool: &Db,
    me: Uuid,
    mut tasks: Vec<MaintenanceTask>,
) -> AppResult<Vec<MaintenanceTask>> {
    if tasks.is_empty() {
        return Ok(tasks);
    }
    let last: Vec<(Uuid, DateTime<Utc>)> = pool
        .all(
            q("SELECT task_id, max(done_at) FROM maintenance_log \
               WHERE owner_id = $1 AND task_id IS NOT NULL GROUP BY task_id")
            .bind(me),
        )
        .await?;
    let last: HashMap<Uuid, DateTime<Utc>> = last.into_iter().collect();
    for t in &mut tasks {
        t.last_done_at = last.get(&t.id).copied();
    }
    let since_of = |t: &MaintenanceTask| t.last_done_at.unwrap_or(t.created_at);
    let earliest = tasks.iter().map(since_of).min().expect("a task");
    // The same prints wear counts: logged by the printer, not waiting.
    let printed: Vec<(Uuid, DateTime<Utc>, Option<i32>)> = pool
        .all(
            q(format!(
                "SELECT p.printer_id, {PRINTED_AT} AS printed_at, p.duration_s \
                 FROM prints p \
                 WHERE p.owner_id = $1 AND {PRINTED_AT} >= $2 \
                   AND p.printer_id IS NOT NULL AND NOT p.awaiting_print"
            ))
            .bind(me)
            .bind(earliest),
        )
        .await?;
    let at = now();
    for t in &mut tasks {
        let since = since_of(t);
        let seconds: i64 = printed
            .iter()
            .filter(|(printer, printed_at, _)| *printer == t.printer_id && *printed_at >= since)
            .map(|(_, _, s)| i64::from(s.unwrap_or(0).max(0)))
            .sum();
        let elapsed = (at - since).max(Duration::zero());
        t.hours_since = (Decimal::from(seconds) / Decimal::from(3600)).round_dp(1);
        t.days_since = elapsed.num_days();
        (t.due, t.due_soon, t.due_reason) =
            status(t.every_hours, t.every_days, t.hours_since, elapsed);
    }
    Ok(tasks)
}

/// Your tasks, for one printer or all of them, by printer and name.
pub async fn tasks(pool: &Db, me: Uuid, printer: Option<Uuid>) -> AppResult<Vec<MaintenanceTask>> {
    if let Some(p) = printer {
        printer_is_mine(pool, me, p).await?;
    }
    let tasks: Vec<MaintenanceTask> = pool
        .all(
            q(format!(
                "{TASK_SELECT} WHERE t.owner_id = $1 AND ($2 IS NULL OR t.printer_id = $2) \
                 ORDER BY lower(p.name), p.id, lower(t.name), t.id"
            ))
            .bind(me)
            .bind(printer),
        )
        .await?;
    with_status(pool, me, tasks).await
}

/// One of your tasks.
async fn task(pool: &Db, me: Uuid, id: Uuid) -> AppResult<MaintenanceTask> {
    let task: MaintenanceTask = pool
        .opt(
            q(format!("{TASK_SELECT} WHERE t.id = $1 AND t.owner_id = $2"))
                .bind(id)
                .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("maintenance task"))?;
    Ok(with_status(pool, me, vec![task])
        .await?
        .pop()
        .expect("the task"))
}

/// Your tasks that are due, for telling. Reads no prints when there are none.
pub async fn due(pool: &Db, me: Uuid) -> AppResult<Vec<MaintenanceTask>> {
    Ok(tasks(pool, me, None)
        .await?
        .into_iter()
        .filter(|t| t.due)
        .collect())
}

fn note(v: Option<String>) -> AppResult<Option<String>> {
    let v = trim_opt(v);
    if v.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(AppError::BadRequest(format!(
            "A note is at most {MAX_NOTE} characters."
        )));
    }
    Ok(v)
}

fn interval(v: Option<i32>, most: i32, what: &str) -> AppResult<Option<i32>> {
    if v.is_some_and(|v| v <= 0 || v > most) {
        return Err(AppError::BadRequest(format!(
            "Every so many {what} is more than 0, or empty."
        )));
    }
    Ok(v)
}

/// Adds a task to your printer (`id` is None) or changes one of its tasks.
pub async fn save_task(
    pool: &Db,
    me: Uuid,
    printer: Uuid,
    id: Option<Uuid>,
    input: SaveMaintenanceTask,
) -> AppResult<MaintenanceTask> {
    printer_is_mine(pool, me, printer).await?;
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("A task needs a name.".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!(
            "A task's name is at most {MAX_NAME} characters."
        )));
    }
    let hours = interval(input.every_hours, MAX_HOURS, "hours")?;
    let days = interval(input.every_days, MAX_DAYS, "days")?;
    if hours.is_none() && days.is_none() {
        return Err(AppError::BadRequest(
            "Set every so many hours, days, or both.".into(),
        ));
    }
    let notes = note(input.notes)?;
    let id = match id {
        None => {
            let id = new_id();
            pool.run(
                q(r#"
                INSERT INTO maintenance_tasks
                    (id, owner_id, printer_id, name, every_hours, every_days, notes, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                "#)
                .bind(id)
                .bind(me)
                .bind(printer)
                .bind(&name)
                .bind(hours)
                .bind(days)
                .bind(&notes)
                .bind(now()),
            )
            .await?;
            id
        }
        Some(id) => {
            let n = pool
                .run(
                    q(r#"
                    UPDATE maintenance_tasks
                    SET name = $4, every_hours = $5, every_days = $6, notes = $7
                    WHERE id = $1 AND owner_id = $2 AND printer_id = $3
                    "#)
                    .bind(id)
                    .bind(me)
                    .bind(printer)
                    .bind(&name)
                    .bind(hours)
                    .bind(days)
                    .bind(&notes),
                )
                .await?;
            if n == 0 {
                return Err(AppError::NotFound("maintenance task"));
            }
            id
        }
    };
    task(pool, me, id).await
}

/// Deletes one of your printer's tasks. Its log entries stay, with the
/// task's name in their note.
pub async fn delete_task(pool: &Db, me: Uuid, printer: Uuid, id: Uuid) -> AppResult<()> {
    printer_is_mine(pool, me, printer).await?;
    let mut tx = pool.begin().await?;
    let name: String = tx
        .scalar_opt(
            q("SELECT name FROM maintenance_tasks \
               WHERE id = $1 AND owner_id = $2 AND printer_id = $3")
            .bind(id)
            .bind(me)
            .bind(printer),
        )
        .await?
        .ok_or(AppError::NotFound("maintenance task"))?;
    keep_name(&mut tx, "task_id", id, &name).await?;
    tx.run(q("DELETE FROM maintenance_tasks WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Before a task or a part goes: its log entries keep `name` in their
/// note, since the link to it is cleared.
pub(super) async fn keep_name(tx: &mut Tx, column: &str, id: Uuid, name: &str) -> AppResult<()> {
    let entries: Vec<(Uuid, Option<String>)> = tx
        .all(
            q(format!(
                "SELECT id, note FROM maintenance_log WHERE {column} = $1"
            ))
            .bind(id),
        )
        .await?;
    for (entry, note) in entries {
        let note = match note {
            Some(n) => format!("{name}: {n}"),
            None => name.to_string(),
        };
        tx.run(
            q("UPDATE maintenance_log SET note = $2 WHERE id = $1")
                .bind(entry)
                .bind(note.chars().take(MAX_NOTE).collect::<String>()),
        )
        .await?;
    }
    Ok(())
}

fn done_at(at: Option<DateTime<Utc>>) -> AppResult<DateTime<Utc>> {
    let current = now();
    match at {
        Some(t) if t > current => Err(AppError::BadRequest(
            "It can't have been done in the future.".into(),
        )),
        Some(t) => Ok(t),
        None => Ok(current),
    }
}

const ENTRY_SELECT: &str = "SELECT l.id, l.printer_id, l.task_id, t.name AS task_name, \
        l.equipment_id, e.name AS equipment_name, l.done_at, l.note, l.created_at \
     FROM maintenance_log l \
     LEFT JOIN maintenance_tasks t ON t.id = l.task_id \
     LEFT JOIN equipment e ON e.id = l.equipment_id";

/// Your printer's log, newest first.
pub async fn log(pool: &Db, me: Uuid, printer: Uuid) -> AppResult<Vec<MaintenanceEntry>> {
    printer_is_mine(pool, me, printer).await?;
    Ok(pool
        .all(
            q(format!(
                "{ENTRY_SELECT} WHERE l.owner_id = $1 AND l.printer_id = $2 \
                 ORDER BY l.done_at DESC, l.created_at DESC, l.id DESC LIMIT {LOG_LIMIT}"
            ))
            .bind(me)
            .bind(printer),
        )
        .await?)
}

/// Writes down something done on your printer: a note, one of its tasks,
/// or both.
pub async fn add_entry(
    pool: &Db,
    me: Uuid,
    printer: Uuid,
    input: NewMaintenanceEntry,
) -> AppResult<MaintenanceEntry> {
    printer_is_mine(pool, me, printer).await?;
    let note = note(input.note)?;
    let at = done_at(input.done_at)?;
    if let Some(task) = input.task_id {
        let ok: bool = pool
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM maintenance_tasks \
                   WHERE id = $1 AND owner_id = $2 AND printer_id = $3)")
                .bind(task)
                .bind(me)
                .bind(printer),
            )
            .await?;
        if !ok {
            return Err(AppError::NotFound("maintenance task"));
        }
    } else if note.is_none() {
        return Err(AppError::BadRequest("Say what was done.".into()));
    }
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO maintenance_log
            (id, owner_id, printer_id, task_id, equipment_id, done_at, note, created_at)
        VALUES ($1, $2, $3, $4, NULL, $5, $6, $7)
        "#)
        .bind(id)
        .bind(me)
        .bind(printer)
        .bind(input.task_id)
        .bind(at)
        .bind(&note)
        .bind(now()),
    )
    .await?;
    Ok(pool
        .one(q(format!("{ENTRY_SELECT} WHERE l.id = $1")).bind(id))
        .await?)
}

/// Deletes an entry from your printer's log: one written by mistake. A
/// task it was for counts from the entry before it again.
pub async fn delete_entry(pool: &Db, me: Uuid, printer: Uuid, id: Uuid) -> AppResult<()> {
    printer_is_mine(pool, me, printer).await?;
    let n = pool
        .run(
            q("DELETE FROM maintenance_log WHERE id = $1 AND owner_id = $2 AND printer_id = $3")
                .bind(id)
                .bind(me)
                .bind(printer),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("maintenance log entry"));
    }
    Ok(())
}

/// One of your tasks was done: it's logged, and its counters start again.
pub async fn done(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: MaintenanceDone,
) -> AppResult<MaintenanceTask> {
    let printer: Uuid = pool
        .scalar_opt(
            q("SELECT printer_id FROM maintenance_tasks WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("maintenance task"))?;
    add_entry(
        pool,
        me,
        printer,
        NewMaintenanceEntry {
            note: input.note,
            done_at: input.done_at,
            task_id: Some(id),
        },
    )
    .await?;
    task(pool, me, id).await
}

/// A part was replaced on `printer`: logged, with the part. Call it in the
/// transaction that resets its wear.
pub(super) async fn log_replaced(
    tx: &mut Tx,
    me: Uuid,
    printer: Uuid,
    equipment: Uuid,
    at: DateTime<Utc>,
) -> AppResult<()> {
    tx.run(
        q(r#"
        INSERT INTO maintenance_log
            (id, owner_id, printer_id, task_id, equipment_id, done_at, note, created_at)
        VALUES ($1, $2, $3, NULL, $4, $5, NULL, $5)
        "#)
        .bind(new_id())
        .bind(me)
        .bind(printer)
        .bind(equipment)
        .bind(at),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn due_by_hours_or_days_whichever_first() {
        let days = Duration::days;
        // Hours alone.
        assert_eq!(
            status(Some(200), None, dec!(199.9), days(1000)),
            (false, true, None)
        );
        assert_eq!(
            status(Some(200), None, dec!(212.4), days(0)),
            (true, false, Some("212 of 200 h".into()))
        );
        assert_eq!(
            status(Some(200), None, dec!(179.9), days(0)),
            (false, false, None)
        );
        assert_eq!(
            status(Some(200), None, dec!(180), days(0)),
            (false, true, None)
        );
        // Days alone.
        assert_eq!(
            status(None, Some(90), dec!(5000), days(89)),
            (false, true, None)
        );
        assert_eq!(
            status(None, Some(90), dec!(0), days(95)),
            (true, false, Some("95 of 90 days".into()))
        );
        assert_eq!(
            status(None, Some(90), dec!(0), days(80)),
            (false, false, None)
        );
        assert_eq!(
            status(None, Some(90), dec!(0), days(81)),
            (false, true, None)
        );
        // Whichever comes first, and both.
        assert_eq!(
            status(Some(200), Some(90), dec!(10), days(90)),
            (true, false, Some("90 of 90 days".into()))
        );
        assert_eq!(
            status(Some(200), Some(90), dec!(250), days(1)),
            (true, false, Some("250 of 200 h".into()))
        );
        assert_eq!(
            status(Some(200), Some(90), dec!(250), days(100)),
            (true, false, Some("250 of 200 h, 100 of 90 days".into()))
        );
    }
}
