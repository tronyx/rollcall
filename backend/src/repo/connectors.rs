//! Connectors: the programs on people's own networks that Rollcall reaches
//! printers through. A connector is added with a pairing code, which it trades
//! once for its own key; only the SHA-256 of either is kept.

use crate::{
    db::{Db, Tx, for_update, insert_ignore, new_id, now, q},
    error::{AppError, AppResult},
    models::Connector,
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
    slices_owner_id: Option<Uuid>,
}

impl From<Row> for Connector {
    fn from(r: Row) -> Self {
        Connector {
            id: r.id,
            name: r.name,
            platform: r.platform,
            version: r.version,
            protocol: r.protocol,
            created_at: r.created_at,
            last_seen_at: r.last_seen_at,
            paired: r.key_hash.is_some(),
            // Only the tunnels know: whoever shows the connector fills it in.
            connected: false,
            slices_owner_id: r.slices_owner_id,
        }
    }
}

const COLUMNS: &str = "id, name, key_hash, platform, version, protocol, created_at, \
                       last_seen_at, slices_owner_id";

/// Whether two hashes are the same, in a time that doesn't depend on where
/// they first differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A connector's name as it is kept.
fn name_of(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest(
            "a Rollcall Connector needs a name".into(),
        ));
    }
    if name.chars().count() > MAX_TEXT {
        return Err(AppError::BadRequest(format!(
            "a Rollcall Connector's name can be at most {MAX_TEXT} characters"
        )));
    }
    Ok(name.to_string())
}

/// What a connector says about itself, made safe to keep and show the way
/// discovery makes what a printer says: no control characters, and no
/// longer than a name there is. None when nothing is left.
fn said(text: &str) -> Option<String> {
    crate::discover::clean(text)
}

/// A connector that waits to be paired: it has a name and the SHA-256 of its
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

/// Trades a pairing code for the connector's key: the connector whose code this
/// is gets `key_hash`, and its code is cleared. None when no connector waits
/// with this code, when the code has run out at `at`, and when it was used
/// already. One update does it, which writes only a row that still has the
/// code and no key: of two trades of one code at the same moment, one wins.
pub async fn redeem(
    pool: &Db,
    code_hash: &[u8],
    at: DateTime<Utc>,
    key_hash: &[u8],
) -> AppResult<Option<Uuid>> {
    // Connectors that send one code at the same moment can deadlock on MySQL
    // and MariaDB, whose row locks on the indexes cross. The one undone
    // tries again and finds the code spent, or still there if the other
    // trade was undone too.
    let mut tries = 0;
    loop {
        match try_redeem(pool, code_hash, at, key_hash).await {
            Err(e) if tries < 2 && crate::db::lost_a_race(&e) => tries += 1,
            done => return Ok(done?),
        }
    }
}

async fn try_redeem(
    pool: &Db,
    code_hash: &[u8],
    at: DateTime<Utc>,
    key_hash: &[u8],
) -> Result<Option<Uuid>, sqlx::Error> {
    // The update and reading whose it was are one step: when the read
    // fails, the update is undone with it, and the code still works. A
    // trade that changed nothing leaves by undoing nothing.
    let mut tx = pool.begin_write().await?;
    let changed = tx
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
    let id: Option<Uuid> = tx
        .scalar_opt(q("SELECT id FROM helpers WHERE key_hash = $1").bind(key_hash))
        .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    tx.commit().await?;
    Ok(Some(id))
}

/// What a connector said it is as it paired, at `at`.
pub async fn met(
    pool: &Db,
    id: Uuid,
    platform: &str,
    version: &str,
    at: DateTime<Utc>,
) -> AppResult<()> {
    pool.run(
        q("UPDATE helpers SET platform = $2, version = $3, last_seen_at = $4 WHERE id = $1")
            .bind(id)
            .bind(said(platform))
            .bind(said(version))
            .bind(at),
    )
    .await?;
    Ok(())
}

/// One connector, paired or still waiting.
pub async fn get(pool: &Db, id: Uuid) -> AppResult<Connector> {
    let row: Option<Row> = pool
        .opt(q(format!("SELECT {COLUMNS} FROM helpers WHERE id = $1")).bind(id))
        .await?;
    row.map(Connector::from)
        .ok_or(AppError::NotFound("connector"))
}

/// The paired connector with this key, by the key's SHA-256.
pub async fn by_key(pool: &Db, key_hash: &[u8]) -> AppResult<Option<Connector>> {
    let row: Option<Row> = pool
        .opt(q(format!("SELECT {COLUMNS} FROM helpers WHERE key_hash = $1")).bind(key_hash))
        .await?;
    // Found by the hash, and compared again in constant time all the same.
    Ok(row
        .filter(|r| r.key_hash.as_deref().is_some_and(|k| same(k, key_hash)))
        .map(Connector::from))
}

/// Every connector, the ones still waiting to be paired too, oldest first.
pub async fn list(pool: &Db) -> AppResult<Vec<Connector>> {
    let rows: Vec<Row> = pool
        .all(q(format!(
            "SELECT {COLUMNS} FROM helpers ORDER BY created_at, id"
        )))
        .await?;
    Ok(rows.into_iter().map(Connector::from).collect())
}

/// The connectors to show at `at`, oldest first: the paired ones, and the
/// ones still waiting whose code works. One whose code has run out is
/// left out (what [`sweep_unpaired`] drops when the next is added), unless
/// a connection points at it.
pub async fn listed(pool: &Db, at: DateTime<Utc>) -> AppResult<Vec<Connector>> {
    let rows: Vec<Row> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM helpers WHERE key_hash IS NOT NULL \
                 OR (code_hash IS NOT NULL AND code_expires_at > $1) \
                 OR EXISTS (SELECT 1 FROM printer_connections c WHERE c.helper_id = helpers.id) \
                 ORDER BY created_at, id"
            ))
            .bind(at),
        )
        .await?;
    Ok(rows.into_iter().map(Connector::from).collect())
}

pub async fn rename(pool: &Db, id: Uuid, name: &str) -> AppResult<()> {
    let name = name_of(name)?;
    // Counted apart from the update: a name that is the same changes no
    // row on MySQL.
    let there: bool = pool
        .scalar(q("SELECT EXISTS (SELECT 1 FROM helpers WHERE id = $1)").bind(id))
        .await?;
    if !there {
        return Err(AppError::NotFound("connector"));
    }
    pool.run(
        q("UPDATE helpers SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(name),
    )
    .await?;
    Ok(())
}

/// Sets whose slices the connector's are; None takes none from it.
pub async fn set_slices_owner(pool: &Db, id: Uuid, owner: Option<Uuid>) -> AppResult<()> {
    pool.run(
        q("UPDATE helpers SET slices_owner_id = $2 WHERE id = $1")
            .bind(id)
            .bind(owner),
    )
    .await?;
    Ok(())
}

/// How long the id of a slice a connector sent is remembered: longer than a
/// connector keeps trying to send one.
const SLICE_IDS: chrono::Duration = chrono::Duration::hours(48);

/// Whether the connector sent the slice `slice` before. Forgets its old ones.
pub async fn has_slice(pool: &Db, id: Uuid, slice: Uuid, at: DateTime<Utc>) -> AppResult<bool> {
    pool.run(
        q("DELETE FROM helper_slices WHERE helper_id = $1 AND received_at < $2")
            .bind(id)
            .bind(at - SLICE_IDS),
    )
    .await?;
    Ok(pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM helper_slices WHERE helper_id = $1 AND slice_id = $2)")
                .bind(id)
                .bind(slice),
        )
        .await?)
}

/// Remembers that the connector's slice `slice` was taken, at `at`.
pub async fn took_slice(pool: &Db, id: Uuid, slice: Uuid, at: DateTime<Utc>) -> AppResult<()> {
    let insert = "INSERT INTO helper_slices (helper_id, slice_id, received_at) VALUES ($1, $2, $3)";
    pool.run(
        q(insert_ignore(pool.backend(), insert))
            .bind(id)
            .bind(slice)
            .bind(at),
    )
    .await?;
    Ok(())
}

/// Notes that the connector connected at `at`, and what it said it is.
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
        .bind(said(platform))
        .bind(said(version))
        .bind(protocol)
        .bind(at),
    )
    .await?;
    Ok(())
}

/// Removes a connector. The connections that went through it are turned off
/// and left without a connector, all in one step with the removal: none of
/// them goes on to reach its printer another way. Each is marked as having
/// lost its connector (`connector_removed`), which a connection that never had
/// one isn't: it stays off until a save says how its printer is reached
/// now. Whether each was on is kept (`enabled_before_removal`), for the
/// form that asks. Returns those printers.
pub async fn remove(pool: &Db, id: Uuid) -> AppResult<Vec<Uuid>> {
    // It reads and then writes: on SQLite it holds the write lock from the
    // start. On PostgreSQL and MySQL the connector's row is locked first: a
    // connection being saved onto this connector has to hold that row too, so
    // it waits until the connector is gone and is then refused. None can
    // slip in between the read and the update below, and be turned off
    // without being returned.
    let mut tx = pool.begin_write().await?;
    let printers = remove_in(&mut tx, id).await?;
    tx.commit().await?;
    Ok(printers)
}

/// [`remove`], as part of a transaction. A paired connector's key is
/// remembered (in `removed_connector_keys`, which backups leave out), so a
/// restore of a backup made before now can't make the key work again: see
/// [`drop_removed_in`].
pub(crate) async fn remove_in(tx: &mut Tx, id: Uuid) -> AppResult<Vec<Uuid>> {
    let there: Option<(Uuid, Option<Vec<u8>>)> = tx
        .opt(
            q(format!(
                "SELECT id, key_hash FROM helpers WHERE id = $1{}",
                for_update(tx.backend())
            ))
            .bind(id),
        )
        .await?;
    let Some((_, key_hash)) = there else {
        return Err(AppError::NotFound("connector"));
    };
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
            // Whether it was on is kept first: MySQL reads a column set
            // earlier in the same statement as it is after that.
            "UPDATE printer_connections SET enabled_before_removal = enabled, enabled = $2, \
           helper_id = NULL, helper_removed = $4, updated_at = $3 WHERE helper_id = $1",
        )
        .bind(id)
        .bind(false)
        .bind(now())
        .bind(true),
    )
    .await?;
    // One that never paired has no key to revoke. A key remembered already
    // (a connector a restore brought back and drops again) stays as it was.
    if let Some(key_hash) = key_hash {
        let insert = "INSERT INTO removed_helper_keys (key_hash, removed_at) VALUES ($1, $2)";
        tx.run(
            q(insert_ignore(tx.backend(), insert))
                .bind(key_hash)
                .bind(now()),
        )
        .await?;
    }
    tx.run(q("DELETE FROM helpers WHERE id = $1").bind(id))
        .await?;
    Ok(printers)
}

/// After a restore has put the backup's connectors in: drops each one whose
/// key was revoked by removing it, as [`remove`] does, printers and all.
/// Its key may have been removed because it leaked; the customer pairs the
/// connector again, which gives it a new key. Returns how many went.
pub(crate) async fn drop_removed_in(tx: &mut Tx) -> AppResult<usize> {
    let ids: Vec<Uuid> = tx
        .column(q("SELECT h.id FROM helpers h \
             JOIN removed_helper_keys r ON r.key_hash = h.key_hash \
             ORDER BY h.id"))
        .await?;
    for id in &ids {
        remove_in(tx, *id).await?;
    }
    Ok(ids.len())
}

/// Drops the connectors that can never be paired: those with no key whose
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
        // What a connector says about itself is held to what a printer's is.
        assert_eq!(said(&"x".repeat(500)).unwrap().len(), 64);
        assert_eq!(
            said(" linux\u{7}-x86\n_64\u{1b}[31m ").unwrap(),
            "linux-x86_64[31m"
        );
        assert_eq!(said(" \n "), None);
    }
}
