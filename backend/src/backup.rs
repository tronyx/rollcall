//! Backups: every table and every photo in one zip file, which any of the
//! three databases can restore. That also makes a backup the way to move
//! Rollcall from one database to another.
//!
//! The zip holds `rollcall.json` (the rows, as JSON), `photos/<file>`, and
//! `models/<file>` for uploaded model files and thumbnails. Files a library
//! scan found stay in the library folder and aren't copied.
//! Backups are written to `BACKUP_DIR`, on a schedule the admin sets, and
//! made or restored from Settings or with `rollcall backup` and
//! `rollcall restore FILE`.
//!
//! The zip also holds `manifest.json`: how many rows each table has, the
//! SHA-256 of the data, and each file with its size, which a check
//! ([`check`]) compares the file with. With a backup password set, the
//! whole zip is encrypted ([`crypt`]) and named `.zip.enc`. After a backup
//! is written it is checked, if that is on, and copied to the remote
//! storage, if one is set up ([`remote`]).

pub mod check;
pub mod crypt;
mod make;
pub mod remote;
mod restore;
mod schedule;
mod stream;
mod tables;
mod values;

pub(crate) use make::name_order;
use make::{DOCUMENTS, document_files, model_files, photo_name_ok, prune_but};
pub use make::{backup_name_ok, create, create_with, list, prune};
use restore::{Plan, check, open_zip, plan, write_plan};
pub use restore::{RestoreOptions, restore, restore_opts, restore_with};
pub(crate) use restore::{Unlocked, unlock};
use schedule::saved_password;
pub use schedule::{
    BackupSettings, run_now, run_with, set_password, settings, spawn_schedule, update_settings,
};
pub use tables::{NOT_BACKED_UP, TABLES, Table};
use values::{from_json, to_json};

use crate::{
    db::{Arg, Db, Kind, Tx, q},
    error::{AppError, AppResult},
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use tokio::sync::Mutex;
use uuid::Uuid;

/// One backup or restore at a time.
static BUSY: Mutex<()> = Mutex::const_new(());

/// Waits for a backup or restore that is running to finish, and holds the
/// next one off until the guard is dropped: for work that mustn't run
/// alongside one, such as the daily clean-up deleting rows a restore is
/// putting back.
pub async fn exclusive() -> tokio::sync::MutexGuard<'static, ()> {
    BUSY.lock().await
}

const FORMAT: &str = "rollcall-backup";
const VERSION: u32 = 1;
const DATA_FILE: &str = "rollcall.json";
const MANIFEST_FILE: &str = "manifest.json";
const MANIFEST_FORMAT: &str = "rollcall-backup-manifest";
/// What a password-protected backup's name ends with, after `.zip`.
const PROTECTED_SUFFIX: &str = ".enc";

#[derive(Clone, Serialize, Deserialize)]
struct Data {
    format: String,
    version: u32,
    created_at: DateTime<Utc>,
    /// The database it came from, for the record.
    database: String,
    tables: BTreeMap<String, Vec<Map<String, Value>>>,
    /// Saved secrets, encrypted with the server's `SECRET_KEY`; none
    /// without one. A restore needs the same key to read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    secrets: Vec<SavedSecret>,
}

/// One encrypted secret of a backup: a column of `secrets::COLUMNS`, and
/// the row it's in (none for `app_settings`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedSecret {
    table: String,
    column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<Uuid>,
    value: String,
}

/// A backup's own list of what it holds (`manifest.json`), written last.
/// A check compares the file with it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    created_at: DateTime<Utc>,
    /// The Rollcall that made it.
    app_version: String,
    database: String,
    /// How many rows each table has.
    tables: BTreeMap<String, usize>,
    /// The SHA-256 of `rollcall.json` as it was written.
    data_sha256: String,
    /// Each photo and model file in the zip, by its name there, and its
    /// size in bytes.
    files: BTreeMap<String, u64>,
}

/// The encrypted secrets to put in a backup. Plain ones never go in.
async fn read_secrets(db: &Db) -> Result<Vec<SavedSecret>> {
    let mut out = Vec::new();
    if !crate::secrets::enabled() {
        return Ok(out);
    }
    for (table, id, column) in crate::secrets::COLUMNS {
        let sql = match id {
            Some(id) => format!("SELECT {id}, {column} FROM {table} WHERE {column} IS NOT NULL"),
            None => format!("SELECT {column} FROM {table} WHERE {column} IS NOT NULL"),
        };
        let kinds: &[Kind] = match id {
            Some(_) => &[Kind::Uuid, Kind::Text],
            None => &[Kind::Text],
        };
        for row in db.rows(q(sql), kinds).await? {
            let (row, value) = match row.as_slice() {
                [Arg::Uuid(Some(id)), Arg::Text(Some(v))] => (Some(*id), v.clone()),
                [Arg::Text(Some(v))] => (None, v.clone()),
                _ => continue,
            };
            if crate::secrets::is_sealed(&value) {
                out.push(SavedSecret {
                    table: table.to_string(),
                    column: column.to_string(),
                    row,
                    value,
                });
            }
        }
    }
    Ok(out)
}

/// A backup's secrets as they go into this database: each readable one,
/// encrypted with the key this server has now. One this server can't read
/// refuses the restore, unless it was asked to go without them.
fn usable_secrets(secrets: &[SavedSecret], without: bool) -> AppResult<Vec<SavedSecret>> {
    let mut out = Vec::new();
    let mut unreadable = 0;
    for s in secrets {
        let known = crate::secrets::COLUMNS
            .iter()
            .any(|(t, id, c)| *t == s.table && *c == s.column && id.is_some() == s.row.is_some());
        if !known {
            continue;
        }
        match crate::secrets::open(&s.value) {
            Some(plain) => out.push(SavedSecret {
                value: crate::secrets::seal(&plain),
                ..s.clone()
            }),
            None => unreadable += 1,
        }
    }
    if unreadable > 0 && !without {
        return Err(AppError::Conflict(format!(
            "This backup holds {unreadable} saved secrets (printer access codes, notification \
             addresses and tokens, passwords) encrypted with a SECRET_KEY that isn't the one this server has. \
             Set the key the backup was made with (as SECRET_KEY, or as SECRET_KEY_OLD next to \
             a new one) and restore again, or restore without the saved secrets and enter them \
             again afterwards."
        )));
    }
    Ok(out)
}

async fn write_secrets(tx: &mut Tx, secrets: &[SavedSecret]) -> Result<()> {
    for s in secrets {
        let Some((table, id, column)) = crate::secrets::COLUMNS
            .iter()
            .find(|(t, _, c)| *t == s.table && *c == s.column)
        else {
            continue;
        };
        let query = match (id, s.row) {
            (Some(id), Some(row)) => q(format!("UPDATE {table} SET {column} = $1 WHERE {id} = $2"))
                .bind(s.value.as_str())
                .bind(row),
            (None, None) => q(format!("UPDATE {table} SET {column} = $1")).bind(s.value.as_str()),
            _ => continue,
        };
        tx.run(query)
            .await
            .with_context(|| format!("restoring a saved secret in {table}"))?;
    }
    Ok(())
}

/// A backup file in `BACKUP_DIR`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct BackupFile {
    pub name: String,
    pub size_bytes: u64,
    pub created_at: DateTime<Utc>,
    /// Protected with the backup password: restoring it needs that.
    pub encrypted: bool,
    /// How its last check went; None when it was never checked.
    pub check: Option<check::Check>,
}

/// What a restore put back.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Restored {
    pub created_at: DateTime<Utc>,
    pub users: usize,
    pub spools: usize,
    pub photos: usize,
}
