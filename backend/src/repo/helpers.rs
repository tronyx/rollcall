//! Helpers: the programs on people's own networks that Rollcall reaches
//! printers through. A helper is added with a pairing code, which it trades
//! once for its own key; only the SHA-256 of either is kept.

use crate::{
    db::{Db, Tx, for_update, new_id, now, q},
    error::{AppError, AppResult},
    models::Helper,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// The longest name, platform or version kept, in characters.
const MAX_TEXT: usize = 200;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    key_hash: Option<Vec<u8>>,
    platform: Option<String>,
    version: Option<String>,
    protocol: Option<i32>,
    created_at: DateTime<Utc>,
    last_seen_at: Option<DateTime<Utc>>,
}

impl From<Row> for Helper {
    fn from(r: Row) -> Self {
        Helper {
            id: r.id,
            name: r.name,
            platform: r.platform,
            version: r.version,
            protocol: r.protocol,
            created_at: r.created_at,
            last_seen_at: r.last_seen_at,
            paired: r.key_hash.is_some(),
            // Only the tunnels know: whoever shows the helper fills it in.
            connected: false,
        }
    }
}

const COLUMNS: &str = "id, name, key_hash, platform, version, protocol, created_at, last_seen_at";

/// Whether two hashes are the same, in a time that doesn't depend on where
/// they first differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A helper's name as it is kept.
fn name_of(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("a helper needs a name".into()));
    }
    if name.chars().count() > MAX_TEXT {
        return Err(AppError::BadRequest(format!(
            "a helper's name can be at most {MAX_TEXT} characters"
        )));
    }
    Ok(name.to_string())
}

/// What a helper says about itself, cut to what the column holds.
fn short(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// A helper that waits to be paired: it has a name and the SHA-256 of its
/// pairing code, which works until `expires_at`, and no key yet.
pub async fn create_pending(
    pool: &Db,
    name: &str,
    created_by: Option<Uuid>,
    code_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> AppResult<Uuid> {
    let name = name_of(name)?;
    let id = new_id();
    pool.run(
        q(
            "INSERT INTO helpers (id, name, code_hash, code_expires_at, created_by, created_at) \
           VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(name)
        .bind(code_hash)
        .bind(expires_at)
        .bind(created_by)
        .bind(now()),
    )
    .await?;
    Ok(id)
}

/// Trades a pairing code for the helper's key: the helper whose code this
/// is gets `key_hash`, and its code is cleared. None when no helper waits
/// with this code, when the code has run out at `at`, and when it was used
/// already. One update does it, which writes only a row that still has the
/// code and no key: of two trades of one code at the same moment, one wins.
pub async fn redeem(
    pool: &Db,
    code_hash: &[u8],
    at: DateTime<Utc>,
    key_hash: &[u8],
) -> AppResult<Option<Uuid>> {
    let changed = pool
        .run(
            q(r#"
            UPDATE helpers SET code_hash = NULL, code_expires_at = NULL, key_hash = $3
            WHERE code_hash = $1 AND key_hash IS NULL AND code_expires_at > $2
            "#)
            .bind(code_hash)
            .bind(at)
            .bind(key_hash),
        )
        .await?;
    if changed == 0 {
        return Ok(None);
    }
    Ok(pool
        .scalar_opt(q("SELECT id FROM helpers WHERE key_hash = $1").bind(key_hash))
        .await?)
}

/// The paired helper with this key, by the key's SHA-256.
pub async fn by_key(pool: &Db, key_hash: &[u8]) -> AppResult<Option<Helper>> {
    let row: Option<Row> = pool
        .opt(q(format!("SELECT {COLUMNS} FROM helpers WHERE key_hash = $1")).bind(key_hash))
        .await?;
    // Found by the hash, and compared again in constant time all the same.
    Ok(row
        .filter(|r| r.key_hash.as_deref().is_some_and(|k| same(k, key_hash)))
        .map(Helper::from))
}

/// Every helper, the ones still waiting to be paired too, oldest first.
pub async fn list(pool: &Db) -> AppResult<Vec<Helper>> {
    let rows: Vec<Row> = pool
        .all(q(format!(
            "SELECT {COLUMNS} FROM helpers ORDER BY created_at, id"
        )))
        .await?;
    Ok(rows.into_iter().map(Helper::from).collect())
}

pub async fn rename(pool: &Db, id: Uuid, name: &str) -> AppResult<()> {
    let name = name_of(name)?;
    // Counted apart from the update: a name that is the same changes no
    // row on MySQL.
    let there: bool = pool
        .scalar(q("SELECT EXISTS (SELECT 1 FROM helpers WHERE id = $1)").bind(id))
        .await?;
    if !there {
        return Err(AppError::NotFound("helper"));
    }
    pool.run(
        q("UPDATE helpers SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(name),
    )
    .await?;
    Ok(())
}

/// Notes that the helper connected at `at`, and what it said it is.
pub async fn seen(
    pool: &Db,
    id: Uuid,
    platform: &str,
    version: &str,
    protocol: i32,
    at: DateTime<Utc>,
) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE helpers SET platform = $2, version = $3, protocol = $4, last_seen_at = $5 \
           WHERE id = $1",
        )
        .bind(id)
        .bind(short(platform))
        .bind(short(version))
        .bind(protocol)
        .bind(at),
    )
    .await?;
    Ok(())
}

/// Removes a helper. The connections that went through it are turned off
/// and left without a helper, all in one step with the removal: none of
/// them goes on to reach its printer another way. Returns those printers.
pub async fn remove(pool: &Db, id: Uuid) -> AppResult<Vec<Uuid>> {
    // It reads and then writes: on SQLite it holds the write lock from the
    // start. On PostgreSQL and MySQL the helper's row is locked first: a
    // connection being saved onto this helper has to hold that row too, so
    // it waits until the helper is gone and is then refused. None can
    // slip in between the read and the update below, and be turned off
    // without being returned.
    let mut tx = pool.begin_write().await?;
    let there: Option<Uuid> = tx
        .scalar_opt(
            q(format!(
                "SELECT id FROM helpers WHERE id = $1{}",
                for_update(tx.backend())
            ))
            .bind(id),
        )
        .await?;
    if there.is_none() {
        return Err(AppError::NotFound("helper"));
    }
    let printers: Vec<Uuid> = tx
        .column(
            q(
                "SELECT printer_id FROM printer_connections WHERE helper_id = $1 \
               ORDER BY printer_id",
            )
            .bind(id),
        )
        .await?;
    tx.run(
        q(
            "UPDATE printer_connections SET enabled = $2, helper_id = NULL, updated_at = $3 \
           WHERE helper_id = $1",
        )
        .bind(id)
        .bind(false)
        .bind(now()),
    )
    .await?;
    tx.run(q("DELETE FROM helpers WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(printers)
}

/// Drops the helpers that can never be paired: those with no key whose
/// code has run out at `at`, or that have no code at all (as after a
/// restore: a backup doesn't hold codes). One that a connection points at
/// is left. Returns how many went.
pub async fn sweep_unpaired(pool: &Db, at: DateTime<Utc>) -> AppResult<u64> {
    Ok(pool.run(sweep(at)).await?)
}

/// [`sweep_unpaired`], as part of a transaction.
pub(crate) async fn sweep_unpaired_in(tx: &mut Tx, at: DateTime<Utc>) -> Result<u64, sqlx::Error> {
    tx.run(sweep(at)).await
}

fn sweep(at: DateTime<Utc>) -> crate::db::Query {
    q("DELETE FROM helpers WHERE key_hash IS NULL \
       AND (code_hash IS NULL OR code_expires_at IS NULL OR code_expires_at <= $1) \
       AND NOT EXISTS (SELECT 1 FROM printer_connections c WHERE c.helper_id = helpers.id)")
    .bind(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_compare_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(name_of("  Workshop ").unwrap(), "Workshop");
        assert!(name_of("   ").is_err());
        assert!(name_of(&"x".repeat(MAX_TEXT + 1)).is_err());
        assert_eq!(short(&"x".repeat(MAX_TEXT + 50)).len(), MAX_TEXT);
    }
}
