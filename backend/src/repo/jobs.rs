//! The `jobs` table: what the background jobs (`crate::jobs`) are doing
//! and how they ended.

use crate::{
    db::{Db, now, q},
    error::AppResult,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// A background job, as the API gives it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Job {
    pub id: Uuid,
    pub owner_id: Uuid,
    /// What it does: `library_scan`, `backup` or `backup_check`.
    pub kind: String,
    /// `running`, `done`, `failed`, `cancelled`, or `interrupted` (Rollcall
    /// stopped while it ran).
    pub state: String,
    /// How far along it is; `total` is 0 while that isn't known.
    pub done: i64,
    pub total: i64,
    /// What it's doing now.
    pub message: Option<String>,
    /// What it made, once it's done.
    pub result: Option<serde_json::Value>,
    /// Why it failed.
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    owner_id: Uuid,
    kind: String,
    state: String,
    done: i64,
    total: i64,
    message: Option<String>,
    result: Option<String>,
    error: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

impl From<Row> for Job {
    fn from(r: Row) -> Self {
        Job {
            id: r.id,
            owner_id: r.owner_id,
            kind: r.kind,
            state: r.state,
            done: r.done,
            total: r.total,
            message: r.message,
            result: r.result.and_then(|t| serde_json::from_str(&t).ok()),
            error: r.error,
            created_at: r.created_at,
            updated_at: r.updated_at,
            finished_at: r.finished_at,
        }
    }
}

const COLUMNS: &str = "id, owner_id, kind, state, done, total, message, result, error, \
                       created_at, updated_at, finished_at";

/// How many jobs a list holds at most.
pub const LIST_LIMIT: i64 = 50;
/// How many finished jobs of one kind an account keeps.
const KEEP: usize = 20;

pub async fn insert(pool: &Db, id: Uuid, owner: Uuid, kind: &str) -> AppResult<Job> {
    let at = now();
    pool.run(
        q(
            "INSERT INTO jobs (id, owner_id, kind, state, done, total, created_at, updated_at) \
           VALUES ($1, $2, $3, 'running', 0, 0, $4, $5)",
        )
        .bind(id)
        .bind(owner)
        .bind(kind)
        .bind(at)
        .bind(at),
    )
    .await?;
    forget_old(pool, owner, kind).await?;
    get(pool, id)
        .await?
        .ok_or(crate::error::AppError::NotFound("job"))
}

/// Deletes an account's oldest finished jobs of a kind, past the last few.
async fn forget_old(pool: &Db, owner: Uuid, kind: &str) -> AppResult<()> {
    let ids: Vec<Uuid> = pool
        .column(
            q(
                "SELECT id FROM jobs WHERE owner_id = $1 AND kind = $2 AND state <> 'running' \
               ORDER BY created_at DESC, id DESC",
            )
            .bind(owner)
            .bind(kind),
        )
        .await?;
    for id in ids.into_iter().skip(KEEP) {
        pool.run(q("DELETE FROM jobs WHERE id = $1").bind(id))
            .await?;
    }
    Ok(())
}

pub async fn get(pool: &Db, id: Uuid) -> AppResult<Option<Job>> {
    let row: Option<Row> = pool
        .opt(q(format!("SELECT {COLUMNS} FROM jobs WHERE id = $1")).bind(id))
        .await?;
    Ok(row.map(Job::from))
}

/// The newest jobs: one account's, or with no owner everyone's. `kind`
/// narrows it to one kind.
pub async fn list(pool: &Db, owner: Option<Uuid>, kind: Option<&str>) -> AppResult<Vec<Job>> {
    let mut sql = format!("SELECT {COLUMNS} FROM jobs");
    let mut wheres = Vec::new();
    let mut n = 0;
    if owner.is_some() {
        n += 1;
        wheres.push(format!("owner_id = ${n}"));
    }
    if kind.is_some() {
        n += 1;
        wheres.push(format!("kind = ${n}"));
    }
    if !wheres.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&wheres.join(" AND "));
    }
    sql.push_str(&format!(
        " ORDER BY created_at DESC, id DESC LIMIT {LIST_LIMIT}"
    ));
    let mut query = q(sql);
    if let Some(owner) = owner {
        query = query.bind(owner);
    }
    if let Some(kind) = kind {
        query = query.bind(kind);
    }
    let rows: Vec<Row> = pool.all(query).await?;
    Ok(rows.into_iter().map(Job::from).collect())
}

/// Notes how far a running job is.
pub async fn progress(
    pool: &Db,
    id: Uuid,
    done: i64,
    total: i64,
    message: Option<&str>,
) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE jobs SET done = $1, total = $2, message = $3, updated_at = $4 \
           WHERE id = $5 AND state = 'running'",
        )
        .bind(done)
        .bind(total)
        .bind(message)
        .bind(now())
        .bind(id),
    )
    .await?;
    Ok(())
}

/// Ends a running job: `state` is how, with what it made or why it failed.
pub async fn finish(
    pool: &Db,
    id: Uuid,
    state: &str,
    result: Option<&serde_json::Value>,
    error: Option<&str>,
) -> AppResult<()> {
    let at = now();
    pool.run(
        q(
            "UPDATE jobs SET state = $1, result = $2, error = $3, updated_at = $4, \
           finished_at = $5 WHERE id = $6 AND state = 'running'",
        )
        .bind(state)
        .bind(result.map(|v| v.to_string()))
        .bind(error.map(|e| e.chars().take(2000).collect::<String>()))
        .bind(at)
        .bind(at)
        .bind(id),
    )
    .await?;
    Ok(())
}

/// At startup: whatever was running when Rollcall stopped was cut off.
/// Returns how many.
pub async fn interrupt_all(pool: &Db) -> AppResult<u64> {
    let at = now();
    Ok(pool
        .run(
            q(
                "UPDATE jobs SET state = 'interrupted', error = $1, updated_at = $2, \
               finished_at = $3 WHERE state = 'running'",
            )
            .bind(crate::jobs::INTERRUPTED)
            .bind(at)
            .bind(at),
        )
        .await?)
}

/// The accounts that may use what only admins can.
pub async fn admins(pool: &Db) -> AppResult<Vec<Uuid>> {
    Ok(pool
        .column(q("SELECT id FROM users WHERE is_admin"))
        .await?)
}
