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
use tokio::sync::mpsc;
use uuid::Uuid;

/// What reading the database hands the zip writer: the data file a piece
/// at a time, then what the manifest and the file list need.
enum Part {
    Bytes(Vec<u8>),
    End(Read),
}

/// What was read, besides the data file itself.
struct Read {
    /// Rows in each table.
    counts: BTreeMap<String, usize>,
    /// The photos and model files the rows name, in the zip's order.
    files: Vec<String>,
}

/// About how much of the data file is gathered before it's handed on.
const PIECE: usize = 256 * 1024;
/// How many pieces may wait for the writer, so reading stays only a little
/// ahead of it.
const PIECES_AHEAD: usize = 4;

/// Reads every table in one transaction that sees them all as of one
/// moment ([`Db::begin_snapshot`]), so the copy is consistent: a print
/// logged while the backup runs is in it whole or not at all.
///
/// The data file ([`Data`] as JSON) is written out a table at a time and
/// handed to the zip writer in pieces, so only one table is held in memory
/// at once, never the whole database.
async fn read_tables(db: &Db, created_at: DateTime<Utc>, out: mpsc::Sender<Part>) -> Result<()> {
    let send = |bytes: Vec<u8>| {
        let out = out.clone();
        async move { out.send(Part::Bytes(bytes)).await.map_err(|_| WriterGone) }
    };
    let mut buf = Vec::with_capacity(PIECE);
    buf.push(b'{');
    field(&mut buf, "format", FORMAT)?;
    field(&mut buf, "version", &VERSION)?;
    field(&mut buf, "created_at", &created_at)?;
    field(&mut buf, "database", db.backend().name())?;
    buf.extend_from_slice(br#""tables":{"#);

    let mut counts = BTreeMap::new();
    let mut photos = Vec::new();
    let mut models = Vec::new();
    let mut tx = db.begin_snapshot().await?;
    for (i, t) in TABLES.iter().enumerate() {
        let cols: Vec<&str> = t.columns.iter().map(|(c, _)| *c).collect();
        let kinds: Vec<Kind> = t.columns.iter().map(|(_, k)| *k).collect();
        let sql = format!("SELECT {} FROM {}", cols.join(", "), t.name);
        let rows = tx
            .rows(q(sql), &kinds)
            .await
            .with_context(|| format!("reading {}", t.name))?;
        counts.insert(t.name.to_string(), rows.len());
        if i > 0 {
            buf.push(b',');
        }
        serde_json::to_writer(&mut buf, t.name)?;
        buf.extend_from_slice(b":[");
        for (n, row) in rows.into_iter().enumerate() {
            let row: Map<String, Value> = cols
                .iter()
                .map(|c| c.to_string())
                .zip(row.into_iter().map(to_json))
                .collect();
            files_of(t.name, &row, &mut photos, &mut models);
            if n > 0 {
                buf.push(b',');
            }
            serde_json::to_writer(&mut buf, &row)?;
            if buf.len() >= PIECE {
                send(std::mem::replace(&mut buf, Vec::with_capacity(PIECE))).await?;
            }
        }
        buf.push(b']');
    }
    drop(tx);
    buf.push(b'}');
    // As `Data` writes them: left out when there are none.
    let secrets = read_secrets(db).await?;
    if !secrets.is_empty() {
        buf.extend_from_slice(br#","secrets":"#);
        serde_json::to_writer(&mut buf, &secrets)?;
    }
    buf.push(b'}');
    send(buf).await?;
    photos.extend(models.into_iter().map(|n| format!("models/{n}")));
    out.send(Part::End(Read {
        counts,
        files: photos,
    }))
    .await
    .map_err(|_| WriterGone)?;
    Ok(())
}

/// The zip writer stopped taking the data file: it failed, or the backup
/// was cancelled, and says why itself.
#[derive(Debug)]
struct WriterGone;

impl std::fmt::Display for WriterGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the backup stopped writing")
    }
}

impl std::error::Error for WriterGone {}

/// Notes the files a row names: a photo, an uploaded model file, a model's
/// thumbnail. As [`model_files`] finds them in a backup that's read back.
fn files_of(
    table: &str,
    row: &Map<String, Value>,
    photos: &mut Vec<String>,
    models: &mut Vec<String>,
) {
    let text = |k: &str| row.get(k).and_then(Value::as_str);
    match table {
        "photos" => photos.extend(text("file_name").map(str::to_string)),
        "model_files" if text("source") == Some("upload") => models.extend(
            text("file_name")
                .filter(|n| photo_name_ok(n))
                .map(str::to_string),
        ),
        "models" => models.extend(
            text("thumbnail")
                .filter(|n| photo_name_ok(n))
                .map(str::to_string),
        ),
        // Already as `documents/<file>`, where they are in the uploads folder.
        "order_documents" => photos.extend(
            text("file_name")
                .filter(|n| photo_name_ok(n))
                .map(|n| format!("{DOCUMENTS}/{n}")),
        ),
        _ => {}
    }
}

/// `"key":value,` at the head of the data file.
fn field<T: serde::Serialize + ?Sized>(buf: &mut Vec<u8>, key: &str, value: &T) -> Result<()> {
    serde_json::to_writer(&mut *buf, key)?;
    buf.push(b':');
    serde_json::to_writer(&mut *buf, value)?;
    buf.push(b',');
    Ok(())
}

/// A photo's file name, as Rollcall writes them: `<uuid>.<ext>`.
pub(super) fn photo_name_ok(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, ext)| {
        Uuid::parse_str(stem).is_ok()
            && !ext.is_empty()
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// The folder the invoice and quote PDFs are in, in the uploads folder and
/// in the backup.
pub(super) const DOCUMENTS: &str = crate::repo::orders::DOCUMENTS_FOLDER;

/// The invoice and quote PDFs given out, as `documents/<file>`.
pub(super) fn document_files(data: &Data) -> Vec<String> {
    data.tables
        .get("order_documents")
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("file_name")?.as_str())
        .filter(|n| photo_name_ok(n))
        .map(|n| format!("{DOCUMENTS}/{n}"))
        .collect()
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
    // Another backup, a restore or the daily clean-up may be running: the
    // job says it's waiting rather than showing nothing.
    let _busy = match BUSY.try_lock() {
        Ok(busy) => busy,
        Err(_) => {
            progress.phase("Waiting for a restore or the daily clean-up to finish", 0);
            BUSY.lock().await
        }
    };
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
    tracing::debug!(
        "backup: {}",
        if password.is_some() {
            "protected with the backup password"
        } else {
            "not protected"
        }
    );
    let created_at = now();
    let ending = if password.is_some() {
        format!(".zip{PROTECTED_SUFFIX}")
    } else {
        ".zip".to_string()
    };
    let stamp = created_at.format("%Y%m%d-%H%M%S").to_string();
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
    let written = partial.clone();
    let told = progress.clone();
    let database = db.backend().name().to_string();
    // The database is read here while the zip is written beside it, a
    // piece of the data file at a time.
    let (parts, from_db) = mpsc::channel(PIECES_AHEAD);
    let writing = tokio::task::spawn_blocking(move || {
        // Deriving the key is slow on purpose, so it's done here.
        let key = password.as_deref().map(crypt::Key::new);
        let head = Head {
            created_at,
            database,
        };
        write_zip(&written, &head, from_db, &uploads, key, &told)
    });
    let (read, written) = tokio::join!(read_tables(db, created_at, parts), writing);
    // When one side fails the other stops too, for want of the first:
    // the first's error is the one that says why.
    let done = match (read, written) {
        (_, Err(panicked)) => Err(panicked.into()),
        (Ok(()), Ok(w)) => w,
        (Err(r), Ok(Err(w))) if r.is::<WriterGone>() => Err(w),
        (Err(r), Ok(_)) => Err(r),
    };
    done.inspect_err(|_| {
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

/// What the manifest says of the backup as a whole.
struct Head {
    created_at: DateTime<Utc>,
    database: String,
}

fn write_zip(
    path: &Path,
    head: &Head,
    parts: mpsc::Receiver<Part>,
    uploads: &Path,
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
            fill_zip(&mut zip, head, parts, uploads, progress)?;
            zip.finish()?.flush()?;
        }
        // A protected backup is encrypted as it is written, so the plain
        // zip never touches the disk. The zip is then written front to
        // back, without going back to fill in sizes.
        Some(key) => {
            let mut zip = zip::ZipWriter::new_stream(crypt::Writer::new(file, key));
            fill_zip(&mut zip, head, parts, uploads, progress)?;
            zip.finish()?.into_inner().finish()?.flush()?;
        }
    }
    Ok(())
}

fn fill_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    head: &Head,
    mut parts: mpsc::Receiver<Part>,
    uploads: &Path,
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
    let read = loop {
        if progress.cancelled() {
            bail!("cancelled");
        }
        match parts.blocking_recv() {
            Some(Part::Bytes(bytes)) => hashing.write_all(&bytes)?,
            Some(Part::End(read)) => break read,
            // Reading failed, and says why itself.
            None => bail!("reading the database stopped"),
        }
    };
    let data_sha256 = crate::secrets::hex(&sha2::Digest::finalize(hashing.hash));
    let photos = &read.files;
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
        let zip_name = if name.starts_with("models/") || name.starts_with("documents/") {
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
        created_at: head.created_at,
        app_version: env!("CARGO_PKG_VERSION").into(),
        database: head.database.clone(),
        tables: read.counts,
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
