//! Making a backup: reading the tables as of one moment, writing the zip,
//! and the files in `BACKUP_DIR`.

use super::{
    BUSY, BackupFile, DATA_FILE, Data, FORMAT, MANIFEST_FILE, MANIFEST_FORMAT, Manifest,
    PROTECTED_SUFFIX, TABLES, VERSION, crypt, read_secrets, saved_password, to_json,
};
use crate::{
    db::{Db, Kind, now, q},
    jobs::Progress,
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, io::Write, path::Path, time::Duration};
use uuid::Uuid;

/// Reads every table in one transaction that sees them all as of one
/// moment ([`Db::begin_snapshot`]), so the copy is consistent: a print
/// logged while the backup runs is in it whole or not at all.
async fn read_tables(db: &Db) -> Result<Data> {
    let mut tx = db.begin_snapshot().await?;
    let mut tables = BTreeMap::new();
    for t in TABLES {
        let cols: Vec<&str> = t.columns.iter().map(|(c, _)| *c).collect();
        let kinds: Vec<Kind> = t.columns.iter().map(|(_, k)| *k).collect();
        let sql = format!("SELECT {} FROM {}", cols.join(", "), t.name);
        let rows = tx
            .rows(q(sql), &kinds)
            .await
            .with_context(|| format!("reading {}", t.name))?;
        let rows = rows
            .into_iter()
            .map(|row| {
                cols.iter()
                    .map(|c| c.to_string())
                    .zip(row.into_iter().map(to_json))
                    .collect::<Map<_, _>>()
            })
            .collect();
        tables.insert(t.name.to_string(), rows);
    }
    drop(tx);
    Ok(Data {
        format: FORMAT.into(),
        version: VERSION,
        created_at: now(),
        database: db.backend().name().into(),
        tables,
        secrets: read_secrets(db).await?,
    })
}

/// A photo's file name, as Rollcall writes them: `<uuid>.<ext>`.
pub(super) fn photo_name_ok(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, ext)| {
        Uuid::parse_str(stem).is_ok()
            && !ext.is_empty()
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// The uploaded model files and thumbnails, as `models/<file>`.
pub(super) fn model_files(data: &Data) -> Vec<String> {
    let files = data
        .tables
        .get("model_files")
        .into_iter()
        .flatten()
        .filter(|r| r.get("source").and_then(Value::as_str) == Some("upload"));
    let names = files.filter_map(|r| r.get("file_name")?.as_str()).chain(
        data.tables
            .get("models")
            .into_iter()
            .flatten()
            .filter_map(|r| r.get("thumbnail")?.as_str()),
    );
    names
        .filter(|n| photo_name_ok(n))
        .map(|n| format!("models/{n}"))
        .collect()
}

/// Backup files are named for when they were made, in UTC.
pub fn backup_name_ok(name: &str) -> bool {
    name.strip_suffix(PROTECTED_SUFFIX)
        .unwrap_or(name)
        .strip_prefix("rollcall-backup-")
        .and_then(|r| r.strip_suffix(".zip"))
        .is_some_and(|stamp| {
            stamp.len() >= 15 && stamp.chars().all(|c| c.is_ascii_digit() || c == '-')
        })
}

/// Where a backup's name puts it in time: its stamp, then its number
/// among the backups of that second (`...-2.zip` came after `....zip`).
/// Plain text order gets that second part wrong.
pub(crate) fn name_order(name: &str) -> (String, u32) {
    let stem = name
        .strip_suffix(PROTECTED_SUFFIX)
        .unwrap_or(name)
        .trim_end_matches(".zip")
        .trim_start_matches("rollcall-backup-");
    // `20261128-030000` or `20261128-030000-2`.
    match stem.match_indices('-').nth(1) {
        Some((at, _)) => (
            stem[..at].to_string(),
            stem[at + 1..].parse().unwrap_or(u32::MAX),
        ),
        None => (stem.to_string(), 1),
    }
}

/// Writes a new backup into `dir` and returns it. With a backup password
/// saved, it is encrypted with that.
pub async fn create(db: &Db, uploads: &Path, dir: &Path) -> Result<BackupFile> {
    create_with(db, uploads, dir, &Progress::none()).await
}

/// [`create`], telling a job how far it is.
pub async fn create_with(
    db: &Db,
    uploads: &Path,
    dir: &Path,
    progress: &Progress,
) -> Result<BackupFile> {
    let _busy = BUSY.lock().await;
    let began = std::time::Instant::now();
    tracing::debug!("backup: starting, into {}", dir.display());
    progress.phase("Reading the database", 0);
    tokio::fs::create_dir_all(dir)
        .await
        .with_context(|| format!("creating BACKUP_DIR {}", dir.display()))?;
    remove_leftovers(dir).await;
    // Before anything is read: a password that can't be used stops the
    // backup rather than letting it be written unprotected.
    let password = saved_password(db).await?;
    let data = read_tables(db).await?;
    let mut photos: Vec<String> = data.tables["photos"]
        .iter()
        .filter_map(|r| r.get("file_name")?.as_str().map(str::to_string))
        .collect();
    photos.extend(model_files(&data));
    tracing::debug!(
        "backup: read {} tables, {} rows; {} files to add; {}",
        data.tables.len(),
        data.tables.values().map(Vec::len).sum::<usize>(),
        photos.len(),
        if password.is_some() {
            "protected with the backup password"
        } else {
            "not protected"
        }
    );
    let ending = if password.is_some() {
        format!(".zip{PROTECTED_SUFFIX}")
    } else {
        ".zip".to_string()
    };
    let stamp = data.created_at.format("%Y%m%d-%H%M%S").to_string();
    let taken = |stem: &str| {
        // A name is taken whichever way the file with it ends.
        let plain = dir.join(format!("{stem}.zip"));
        let protected = dir.join(format!("{stem}.zip{PROTECTED_SUFFIX}"));
        async move {
            tokio::fs::try_exists(plain).await.unwrap_or(false)
                || tokio::fs::try_exists(protected).await.unwrap_or(false)
        }
    };
    let mut stem = format!("rollcall-backup-{stamp}");
    let mut n = 1;
    while taken(&stem).await {
        n += 1;
        stem = format!("rollcall-backup-{stamp}-{n}");
    }
    let name = format!("{stem}{ending}");
    let path = dir.join(&name);
    let partial = dir.join(format!(".{name}.partial"));
    let uploads = uploads.to_path_buf();
    let created_at = data.created_at;
    let written = partial.clone();
    let told = progress.clone();
    tokio::task::spawn_blocking(move || {
        // Deriving the key is slow on purpose, so it's done here.
        let key = password.as_deref().map(crypt::Key::new);
        write_zip(&written, &data, &uploads, &photos, key, &told)
    })
    .await?
    .inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })?;
    tokio::fs::rename(&partial, &path).await?;
    let size_bytes = tokio::fs::metadata(&path).await?.len();
    tracing::info!("backup written to {}", path.display());
    tracing::debug!(
        "backup: {name} is {size_bytes} bytes, written in {:.1} s",
        began.elapsed().as_secs_f64()
    );
    Ok(BackupFile {
        encrypted: name.ends_with(PROTECTED_SUFFIX),
        name,
        size_bytes,
        created_at,
        check: None,
    })
}

/// Deletes what a backup that was cut off (Rollcall stopped, or the job
/// was) left half written, once it is a day old.
async fn remove_leftovers(dir: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with(".rollcall-backup-") && name.ends_with(".partial");
        let old = entry
            .metadata()
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        if ours && old {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// Passes what is written through, keeping its SHA-256.
struct Hashing<'a, W: Write> {
    inner: &'a mut W,
    hash: sha2::Sha256,
}

impl<W: Write> Write for Hashing<'_, W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(data)?;
        sha2::Digest::update(&mut self.hash, &data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn write_zip(
    path: &Path,
    data: &Data,
    uploads: &Path,
    photos: &[String],
    key: Option<crypt::Key>,
    progress: &Progress,
) -> Result<()> {
    // Backups hold password hashes and saved secrets: owner-only.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    let file = std::io::BufWriter::new(file);
    match key {
        None => {
            let mut zip = zip::ZipWriter::new(file);
            fill_zip(&mut zip, data, uploads, photos, progress)?;
            zip.finish()?.flush()?;
        }
        // A protected backup is encrypted as it is written, so the plain
        // zip never touches the disk. The zip is then written front to
        // back, without going back to fill in sizes.
        Some(key) => {
            let mut zip = zip::ZipWriter::new_stream(crypt::Writer::new(file, key));
            fill_zip(&mut zip, data, uploads, photos, progress)?;
            zip.finish()?.into_inner().finish()?.flush()?;
        }
    }
    Ok(())
}

fn fill_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    data: &Data,
    uploads: &Path,
    photos: &[String],
    progress: &Progress,
) -> Result<()> {
    let deflate = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    progress.phase("Writing the data", 0);
    zip.start_file(DATA_FILE, deflate)?;
    let mut hashing = Hashing {
        inner: &mut *zip,
        hash: sha2::Digest::new(),
    };
    serde_json::to_writer(&mut hashing, data)?;
    let data_sha256 = crate::secrets::hex(&sha2::Digest::finalize(hashing.hash));
    // Photos are compressed already.
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let mut files = BTreeMap::new();
    progress.phase("Adding photos and model files", photos.len() as u64);
    // Model files are `models/<file>`, in a folder of their own.
    for (i, name) in photos.iter().enumerate() {
        // Nothing but the half-written file is left behind.
        if progress.cancelled() {
            bail!("cancelled");
        }
        let zip_name = if name.starts_with("models/") {
            name.clone()
        } else {
            format!("photos/{name}")
        };
        match std::fs::File::open(uploads.join(name)) {
            Ok(mut f) => {
                zip.start_file(zip_name.as_str(), stored)?;
                let size = std::io::copy(&mut f, zip)?;
                files.insert(zip_name, size);
            }
            Err(e) => tracing::warn!("backup: skipping {name}: {e}"),
        }
        progress.at(i as u64 + 1, photos.len() as u64);
    }
    let manifest = Manifest {
        format: MANIFEST_FORMAT.into(),
        version: VERSION,
        created_at: data.created_at,
        app_version: env!("CARGO_PKG_VERSION").into(),
        database: data.database.clone(),
        tables: data
            .tables
            .iter()
            .map(|(name, rows)| (name.clone(), rows.len()))
            .collect(),
        data_sha256,
        files,
    };
    zip.start_file(MANIFEST_FILE, deflate)?;
    serde_json::to_writer(&mut *zip, &manifest)?;
    Ok(())
}

/// The backups in `dir`, newest first.
pub async fn list(dir: &Path) -> Result<Vec<BackupFile>> {
    let mut out = Vec::new();
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().await?;
        if backup_name_ok(&name) && meta.is_file() {
            out.push(BackupFile {
                encrypted: name.ends_with(PROTECTED_SUFFIX),
                name,
                size_bytes: meta.len(),
                created_at: meta
                    .modified()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|_| now()),
                check: None,
            });
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.name.cmp(&a.name)));
    Ok(out)
}

/// Deletes all but the newest `keep` backups. Returns how many it deleted.
pub async fn prune(dir: &Path, keep: usize) -> Result<usize> {
    prune_but(dir, keep, None).await
}

/// [`prune`], leaving the backup named `spare` whatever its age.
pub(super) async fn prune_but(dir: &Path, keep: usize, spare: Option<&str>) -> Result<usize> {
    let all = list(dir).await?;
    let mut removed = 0;
    for b in all.iter().skip(keep) {
        if spare == Some(b.name.as_str()) {
            continue;
        }
        tokio::fs::remove_file(dir.join(&b.name)).await?;
        tracing::debug!("backup: deleted {}, beyond the {keep} kept", b.name);
        removed += 1;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names() {
        for ok in [
            "rollcall-backup-20261128-030000.zip",
            "rollcall-backup-20261128-030000-2.zip",
            "rollcall-backup-20261128-030000.zip.enc",
            "rollcall-backup-20261128-030000-12.zip.enc",
        ] {
            assert!(backup_name_ok(ok), "{ok}");
        }
        for bad in [
            "rollcall-backup-.zip",
            "rollcall-backup-20261128-030000.zip.partial",
            "rollcall-backup-20261128-030000.enc",
            "../rollcall-backup-20261128-030000.zip",
            "rollcall-backup-2026/128-030000.zip",
            ".upload-1.zip",
        ] {
            assert!(!backup_name_ok(bad), "{bad}");
        }
        // Newest last, whatever the text order of the names is.
        let mut names = vec![
            "rollcall-backup-20261128-030000-10.zip",
            "rollcall-backup-20261128-030000.zip.enc",
            "rollcall-backup-20261129-010000.zip",
            "rollcall-backup-20261128-030000-2.zip.enc",
            "rollcall-backup-20261127-235959.zip",
        ];
        names.sort_by_key(|n| name_order(n));
        assert_eq!(
            names,
            [
                "rollcall-backup-20261127-235959.zip",
                "rollcall-backup-20261128-030000.zip.enc",
                "rollcall-backup-20261128-030000-2.zip.enc",
                "rollcall-backup-20261128-030000-10.zip",
                "rollcall-backup-20261129-010000.zip",
            ]
        );
    }
}
