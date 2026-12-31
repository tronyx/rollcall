//! Checking a backup: proof that it can be restored, without touching the
//! live database.
//!
//! A check reads the whole file back (every entry to its end, so the zip's
//! checksums catch a damaged one; a protected backup is decrypted on the
//! way), compares it with the backup's own list of what it holds
//! (`manifest.json`: the rows of each table, the SHA-256 of the data, each
//! file and its size), turns every value into its column's type, makes sure
//! the saved secrets can be read with the `SECRET_KEY` this server has, and
//! then restores the rows into a new, empty SQLite database in a temporary
//! folder that has this version's schema. That last step is the restore
//! itself, constraints and all, only somewhere it doesn't matter. The
//! folder is deleted afterwards.

use super::{DATA_FILE, MANIFEST_FILE, Manifest, Plan, SavedSecret, TABLES, Unlocked};
use crate::{
    db::{Db, now, q},
    error::AppResult,
    jobs::Progress,
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, path::Path};

/// The most a backup's own list of its contents unpacks to.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

/// How the last check of a backup went.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = BackupCheck)]
pub struct Check {
    pub checked_at: DateTime<Utc>,
    pub ok: bool,
    /// What was read back, or what is wrong with it.
    pub detail: Option<String>,
}

/// What a check found: the backup is good, or it isn't and why. Trouble
/// that isn't the backup's (no room for the temporary database) is an
/// error instead, and leaves no verdict.
enum Verdict {
    Passed(String),
    Failed(String),
}

/// Checks the backup `name` in `dir` and notes the result beside it.
/// `password` opens a protected backup made with another password than
/// the saved one.
pub async fn run(
    db: &Db,
    dir: &Path,
    name: &str,
    password: Option<&str>,
    progress: &Progress,
) -> AppResult<Check> {
    let path = dir.join(name);
    let unlocked = super::unlock(db, &path, password).await?;
    run_unlocked(db, dir, name, unlocked, progress).await
}

/// [`run`], for a backup whose password was already tried.
pub(crate) async fn run_unlocked(
    db: &Db,
    dir: &Path,
    name: &str,
    unlocked: Unlocked,
    progress: &Progress,
) -> AppResult<Check> {
    let path = dir.join(name);
    let verdict = verify(&path, unlocked, progress).await?;
    let check = match verdict {
        Verdict::Passed(what) => Check {
            checked_at: now(),
            ok: true,
            detail: Some(what),
        },
        Verdict::Failed(why) => {
            tracing::warn!("the backup {name} didn't pass its check: {why}");
            Check {
                checked_at: now(),
                ok: false,
                detail: Some(why.chars().take(1000).collect()),
            }
        }
    };
    save(db, name, &check).await?;
    Ok(check)
}

async fn save(db: &Db, name: &str, check: &Check) -> AppResult<()> {
    let mut tx = db.begin().await?;
    tx.run(q("DELETE FROM backup_checks WHERE name = $1").bind(name))
        .await?;
    tx.run(
        q("INSERT INTO backup_checks (name, checked_at, ok, detail) VALUES ($1, $2, $3, $4)")
            .bind(name)
            .bind(check.checked_at)
            .bind(check.ok)
            .bind(check.detail.clone()),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The last check of each backup that has one, by file name.
pub async fn all(db: &Db) -> AppResult<BTreeMap<String, Check>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        name: String,
        checked_at: DateTime<Utc>,
        ok: bool,
        detail: Option<String>,
    }
    let rows: Vec<Row> = db
        .all(q("SELECT name, checked_at, ok, detail FROM backup_checks"))
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.name,
                Check {
                    checked_at: r.checked_at,
                    ok: r.ok,
                    detail: r.detail,
                },
            )
        })
        .collect())
}

/// Forgets the checks of backups that are gone: every one whose file isn't
/// among `names`.
pub async fn forget_all_but(db: &Db, names: &[String]) -> AppResult<()> {
    let known: Vec<String> = db.column(q("SELECT name FROM backup_checks")).await?;
    for name in known.iter().filter(|n| !names.contains(n)) {
        forget(db, name).await?;
    }
    Ok(())
}

/// The newest backup in `dir` whose last check passed.
pub(super) async fn newest_good(db: &Db, dir: &Path) -> Option<String> {
    let good: Vec<String> = db
        .column(q("SELECT name FROM backup_checks WHERE ok = $1").bind(true))
        .await
        .ok()?;
    let mut there = Vec::new();
    for name in good {
        if tokio::fs::try_exists(dir.join(&name))
            .await
            .unwrap_or(false)
        {
            there.push(name);
        }
    }
    there.into_iter().max_by_key(|n| super::name_order(n))
}

pub async fn forget(db: &Db, name: &str) -> AppResult<()> {
    db.run(q("DELETE FROM backup_checks WHERE name = $1").bind(name))
        .await?;
    Ok(())
}

/// What reading the file back gave.
struct ReadBack {
    plan: Plan,
    files: usize,
    notes: Vec<String>,
}

async fn verify(path: &Path, unlocked: Unlocked, progress: &Progress) -> Result<Verdict> {
    progress.phase("Reading the backup back", 0);
    let read = {
        let (path, progress, unlocked) = (path.to_path_buf(), progress.clone(), unlocked.clone());
        tokio::task::spawn_blocking(move || read_back(&path, &unlocked, &progress)).await?
    };
    if progress.cancelled() {
        bail!("cancelled");
    }
    let read = match read {
        Ok(read) => read,
        Err(e) => return Ok(Verdict::Failed(format!("{e:#}"))),
    };
    let secrets = match super::usable_secrets(read.plan.secrets(), false) {
        Ok(secrets) => secrets,
        Err(e) => return Ok(Verdict::Failed(e.to_string())),
    };
    let total: usize = TABLES.iter().map(|t| read.plan.rows_of(t.name)).sum();
    progress.phase("Loading it into an empty database", 0);
    if let Some(why) = load(path, &unlocked, &read.plan, &secrets).await? {
        return Ok(Verdict::Failed(why));
    }
    let tables = TABLES
        .iter()
        .filter(|t| read.plan.rows_of(t.name) > 0)
        .count();
    let count =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut what = format!(
        "Read back and loaded into an empty database: {} in {}, {}{}.",
        count(total, "row", "rows"),
        count(tables, "table", "tables"),
        count(read.files, "file", "files"),
        match secrets.len() {
            0 => String::new(),
            n => format!(", {}", count(n, "saved secret", "saved secrets")),
        }
    );
    for note in read.notes {
        what.push(' ');
        what.push_str(&note);
    }
    Ok(Verdict::Passed(what))
}

/// Reads every entry of the zip to its end and compares what is there
/// with the backup's own list.
fn read_back(path: &Path, unlocked: &Unlocked, progress: &Progress) -> Result<ReadBack> {
    let plan = super::plan(path, unlocked)?;
    let mut zip = super::open_zip(path, unlocked)?;
    let manifest: Option<Manifest> = match zip.by_name(MANIFEST_FILE) {
        Ok(entry) => {
            let mut text = String::new();
            entry
                .take(MAX_MANIFEST_BYTES)
                .read_to_string(&mut text)
                .context("reading the backup's list of its contents")?;
            Some(serde_json::from_str(&text).context("reading the backup's list of its contents")?)
        }
        Err(_) => None,
    };

    // Every entry to its end: the zip checks each against its checksum
    // as the last byte is read.
    let mut sizes: BTreeMap<String, u64> = BTreeMap::new();
    let mut data_sha256 = None;
    let count = zip.len() as u64;
    let mut buf = vec![0u8; 256 * 1024];
    for i in 0..zip.len() {
        if progress.cancelled() {
            bail!("cancelled");
        }
        let mut entry = zip.by_index(i).context("reading the backup")?;
        let name = entry
            .name()
            .map(|n| n.to_string())
            .unwrap_or_else(|_| format!("entry {i}"));
        let mut hash = (name == DATA_FILE).then(Sha256::new);
        let mut size = 0u64;
        loop {
            let n = entry
                .read(&mut buf)
                .with_context(|| format!("{name} is damaged"))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if let Some(h) = &mut hash {
                h.update(&buf[..n]);
            }
        }
        if let Some(h) = hash {
            data_sha256 = Some(crate::secrets::hex(&h.finalize()));
        }
        sizes.insert(name, size);
        progress.at(i as u64 + 1, count);
    }

    let mut notes = Vec::new();
    let files = sizes
        .keys()
        .filter(|n| {
            n.starts_with("photos/") || n.starts_with("models/") || n.starts_with("documents/")
        })
        .count();
    match &manifest {
        Some(m) => {
            for (table, rows) in &m.tables {
                let have = plan.count(table);
                if have != *rows {
                    bail!(
                        "{table} has {have} rows, but the backup's own list says {rows}: the \
                         file was changed or damaged"
                    );
                }
            }
            if let Some((extra, _)) = plan
                .tables()
                .into_iter()
                .find(|(t, _)| !m.tables.contains_key(t))
            {
                bail!("{extra} isn't on the backup's own list of its tables");
            }
            if data_sha256.as_deref() != Some(m.data_sha256.as_str()) {
                bail!("the data doesn't match the checksum the backup was made with");
            }
            for (file, size) in &m.files {
                match sizes.get(file) {
                    Some(have) if have == size => {}
                    Some(_) => bail!("{file} isn't the size it was when the backup was made"),
                    None => bail!("{file} is on the backup's list but not in the file"),
                }
            }
        }
        None => notes.push(
            "It was made by an older version, without a list of its contents to compare with."
                .to_string(),
        ),
    }
    // Photos that were already gone from the disk when the backup was made
    // aren't in it. A restore goes ahead without them, so this is a note.
    let gone = plan
        .files()
        .iter()
        .filter(|n| !sizes.contains_key(*n))
        .count();
    if gone > 0 {
        notes.push(format!(
            "{gone} photos or model files the data names weren't on the disk when it was made."
        ));
    }
    Ok(ReadBack { plan, files, notes })
}

/// Restores the rows into a new SQLite database in a temporary folder.
/// Why they don't load, if they don't.
async fn load(
    backup: &Path,
    unlocked: &Unlocked,
    plan: &Plan,
    secrets: &[SavedSecret],
) -> Result<Option<String>> {
    let dir = scratch_dir(backup).await?;
    let result = load_in(&dir, backup, unlocked, plan, secrets).await;
    if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        tracing::warn!("could not delete {}: {e}", dir.display());
    }
    result
}

/// A new folder only Rollcall's user can read, for the throwaway database:
/// in the system's temporary folder, or, where that can't be written (a
/// read-only container without one), next to the backup, in a folder
/// whose name the list of backups leaves out.
async fn scratch_dir(backup: &Path) -> Result<std::path::PathBuf> {
    let name = format!("rollcall-check-{}", crate::db::new_id());
    let beside = backup
        .parent()
        .map(|dir| dir.join(format!(".{name}")))
        .unwrap_or_else(|| std::path::PathBuf::from(format!(".{name}")));
    let mut last = None;
    for dir in [std::env::temp_dir().join(&name), beside] {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = tokio::fs::DirBuilder::new();
        // It holds every account's data for a moment.
        #[cfg(unix)]
        builder.mode(0o700);
        match builder.create(&dir).await {
            Ok(()) => return Ok(dir),
            Err(e) => last = Some((dir, e)),
        }
    }
    let (dir, e) = last.expect("two places were tried");
    Err(e).with_context(|| format!("making the temporary folder {}", dir.display()))
}

async fn load_in(
    dir: &Path,
    backup: &Path,
    unlocked: &Unlocked,
    plan: &Plan,
    secrets: &[SavedSecret],
) -> Result<Option<String>> {
    let url = format!("sqlite://{}", dir.join("check.db").display());
    let db = crate::db::connect(&url)
        .await
        .context("making a database to load the backup into")?;
    let outcome = async {
        crate::db::migrate(&db).await?;
        let mut tx = db.begin().await?;
        if let Err(e) = super::write_plan(&mut tx, plan, backup, unlocked).await {
            return Ok(Some(format!("it doesn't load into a database: {e:#}")));
        }
        if let Err(e) = super::write_secrets(&mut tx, secrets).await {
            return Ok(Some(format!("it doesn't load into a database: {e:#}")));
        }
        if let Err(e) = tx.commit().await {
            return Ok(Some(format!("it doesn't load into a database: {e}")));
        }
        for table in TABLES {
            // The one row of settings is updated, not put in.
            if table.name == "app_settings" {
                continue;
            }
            let rows = plan.rows_of(table.name);
            let loaded: i64 = db
                .scalar(q(format!("SELECT count(*) FROM {}", table.name)))
                .await?;
            if loaded != rows as i64 {
                return Ok(Some(format!(
                    "{} loaded {loaded} of its {rows} rows",
                    table.name
                )));
            }
        }
        Ok(None)
    }
    .await;
    db.close().await;
    outcome
}
