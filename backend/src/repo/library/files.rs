//! A model's files and pictures: reading and deleting them, duplicates,
//! thumbnails, files left behind, and links a slicer can open.

use super::{NewFile, dir, get, row, summary};
use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    model_files,
    models::{DuplicateFile, DuplicateFiles, LibraryModel, ModelFile, OpenLink},
};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// One file you can see, with where it is.
pub async fn file(pool: &Db, me: Uuid, id: Uuid) -> AppResult<(ModelFile, String)> {
    #[derive(sqlx::FromRow)]
    struct FileRow {
        #[sqlx(flatten)]
        file: ModelFile,
        file_name: String,
    }
    let r: FileRow = pool
        .opt(
            q(
                "SELECT f.id, f.model_id, f.source, f.original_name, f.format, f.size_bytes, \
               f.sha256, f.created_at, f.print_printer, f.print_nozzle_mm, f.print_layer_mm, \
               f.print_bed_type, f.size_x_mm, f.size_y_mm, f.size_z_mm, f.file_name \
               FROM model_files f JOIN models m ON m.id = f.model_id \
               WHERE f.id = $1 AND m.owner_id = $2",
            )
            .bind(id)
            .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("file"))?;
    Ok((r.file.with_url(), r.file_name))
}

/// Where a file is on disk.
pub fn file_path(
    uploads: &Path,
    library: &Path,
    f: &ModelFile,
    file_name: &str,
) -> Option<PathBuf> {
    if f.source == "library" {
        model_files::library_path(library, file_name)
    } else {
        Some(dir(uploads).join(file_name))
    }
}

/// The files of one of your models, with where each is.
pub async fn files_of(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    library: &Path,
    id: Uuid,
) -> AppResult<(String, Vec<(ModelFile, Option<PathBuf>)>)> {
    let detail = get(pool, me, id).await?;
    let mut out = Vec::new();
    for f in detail.files {
        let (f, name) = file(pool, me, f.id).await?;
        let path = file_path(uploads, library, &f, &name);
        out.push((f, path));
    }
    Ok((detail.model.name, out))
}

/// Removes one file from its model (and from disk, if it was uploaded).
pub async fn delete_file(pool: &Db, me: Uuid, uploads: &Path, id: Uuid) -> AppResult<()> {
    let (f, name) = file(pool, me, id).await?;
    pool.run(q("DELETE FROM model_files WHERE id = $1").bind(id))
        .await?;
    pool.run(
        q("UPDATE models SET updated_at = $2 WHERE id = $1")
            .bind(f.model_id)
            .bind(now()),
    )
    .await?;
    if f.source == "upload" {
        let _ = tokio::fs::remove_file(dir(uploads).join(name)).await;
    }
    Ok(())
}

/// The picture's file name, if the model has one.
pub async fn thumbnail(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Option<String>> {
    Ok(row(pool, me, id).await?.thumbnail)
}

/// Saves a new picture for a model (`bytes` is an image already checked).
pub async fn set_thumbnail(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    id: Uuid,
    bytes: &[u8],
    ext: &str,
) -> AppResult<LibraryModel> {
    let old = row(pool, me, id).await?.thumbnail;
    let d = dir(uploads);
    tokio::fs::create_dir_all(&d)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    let name = format!("{}.{ext}", Uuid::now_v7());
    tokio::fs::write(d.join(&name), bytes)
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    pool.run(
        q("UPDATE models SET thumbnail = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(name)
            .bind(now()),
    )
    .await?;
    if let Some(o) = old {
        let _ = tokio::fs::remove_file(d.join(o)).await;
    }
    summary(pool, me, id).await
}

pub async fn clear_thumbnail(pool: &Db, me: Uuid, uploads: &Path, id: Uuid) -> AppResult<()> {
    if let Some(o) = row(pool, me, id).await?.thumbnail {
        pool.run(
            q("UPDATE models SET thumbnail = NULL, updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now()),
        )
        .await?;
        let _ = tokio::fs::remove_file(dir(uploads).join(o)).await;
    }
    Ok(())
}

/// Files whose contents match another of your files.
pub async fn duplicates(pool: &Db, me: Uuid) -> AppResult<Vec<DuplicateFiles>> {
    #[derive(sqlx::FromRow)]
    struct DupRow {
        id: Uuid,
        model_id: Uuid,
        model_name: String,
        original_name: String,
        sha256: String,
        size_bytes: i64,
    }
    let rows: Vec<DupRow> = pool
        .all(
            q(r#"
            SELECT f.id, f.model_id, m.name AS model_name, f.original_name, f.sha256, f.size_bytes
            FROM model_files f JOIN models m ON m.id = f.model_id
            WHERE m.owner_id = $1 AND f.sha256 IN (
                SELECT f2.sha256 FROM model_files f2 JOIN models m2 ON m2.id = f2.model_id
                WHERE m2.owner_id = $1 GROUP BY f2.sha256 HAVING count(*) > 1)
            ORDER BY f.sha256, f.created_at, f.id
            "#)
            .bind(me),
        )
        .await?;
    let mut groups: BTreeMap<String, DuplicateFiles> = BTreeMap::new();
    for r in rows {
        groups
            .entry(r.sha256.clone())
            .or_insert_with(|| DuplicateFiles {
                sha256: r.sha256.clone(),
                size_bytes: r.size_bytes,
                files: Vec::new(),
            })
            .files
            .push(DuplicateFile {
                id: r.id,
                model_id: r.model_id,
                model_name: r.model_name,
                original_name: r.original_name,
                sha256: r.sha256,
            });
    }
    let mut out: Vec<DuplicateFiles> = groups.into_values().collect();
    out.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then(a.sha256.cmp(&b.sha256))
    });
    Ok(out)
}

/// The picture inside the first 3MF of these files, saved in the models
/// folder.
pub async fn first_thumbnail(uploads: &Path, root: &Path, files: &[NewFile]) -> Option<String> {
    let d = dir(uploads);
    let paths: Vec<PathBuf> = files
        .iter()
        .filter(|f| f.format == "3mf")
        .map(|f| {
            if f.source == "library" {
                root.join(&f.file_name)
            } else {
                d.join(&f.file_name)
            }
        })
        .collect();
    let bytes = tokio::task::spawn_blocking(move || {
        paths.iter().find_map(|p| model_files::threemf_thumbnail(p))
    })
    .await
    .ok()??;
    save_picture(uploads, &bytes).await
}

/// Saves a picture in the models folder; its new file name.
pub async fn save_picture(uploads: &Path, bytes: &[u8]) -> Option<String> {
    let (_, ext) = crate::models::sniff_image(bytes)?;
    let d = dir(uploads);
    tokio::fs::create_dir_all(&d).await.ok()?;
    let name = format!("{}.{ext}", Uuid::now_v7());
    tokio::fs::write(d.join(&name), bytes).await.ok()?;
    Some(name)
}

/// Removes files in the models folder that no row names: left behind when
/// an upload failed half way, or a restore replaced the library.
pub async fn remove_orphan_files(pool: &Db, uploads: &Path) -> anyhow::Result<usize> {
    let d = dir(uploads);
    let mut entries = match tokio::fs::read_dir(&d).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut known: HashSet<String> = pool
        .column::<String>(q(
            "SELECT file_name FROM model_files WHERE source = 'upload'",
        ))
        .await?
        .into_iter()
        .collect();
    known.extend(
        pool.column::<String>(q(
            "SELECT thumbnail FROM models WHERE thumbnail IS NOT NULL",
        ))
        .await?,
    );
    let mut removed = 0;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stem = name.trim_start_matches('.');
        let ours = stem
            .split_once('.')
            .is_some_and(|(s, _)| Uuid::parse_str(s).is_ok());
        if ours && !known.contains(&name) && entry.file_type().await?.is_file() {
            tokio::fs::remove_file(entry.path()).await?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// How long a link for a slicer works.
const OPEN_LINK_MINUTES: i64 = 15;

/// A link a slicer can fetch one of your files from without signing in,
/// for a few minutes.
pub async fn open_link(pool: &Db, me: Uuid, id: Uuid) -> AppResult<OpenLink> {
    let (f, _) = file(pool, me, id).await?;
    pool.run(q("DELETE FROM model_file_links WHERE expires_at < $1").bind(now()))
        .await?;
    let token = crate::auth::new_secret();
    let expires_at = now() + chrono::Duration::minutes(OPEN_LINK_MINUTES);
    pool.run(
        q("INSERT INTO model_file_links (token_hash, file_id, expires_at) VALUES ($1, $2, $3)")
            .bind(crate::auth::hash_secret(&token))
            .bind(f.id)
            .bind(expires_at),
    )
    .await?;
    // The name at the end tells the slicer what kind of file it is.
    let name: String = model_files::base_name(&f.original_name)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(OpenLink {
        url: format!("/api/open/{token}/{name}"),
        expires_at,
    })
}

/// The file a slicer link points to, while it works.
pub async fn opened(pool: &Db, token: &str) -> AppResult<(ModelFile, String)> {
    #[derive(sqlx::FromRow)]
    struct LinkRow {
        #[sqlx(flatten)]
        file: ModelFile,
        file_name: String,
    }
    let r: LinkRow = pool
        .opt(
            q(
                "SELECT f.id, f.model_id, f.source, f.original_name, f.format, f.size_bytes, \
               f.sha256, f.created_at, f.print_printer, f.print_nozzle_mm, f.print_layer_mm, \
               f.print_bed_type, f.size_x_mm, f.size_y_mm, f.size_z_mm, f.file_name \
               FROM model_file_links l JOIN model_files f ON f.id = l.file_id \
               WHERE l.token_hash = $1 AND l.expires_at > $2",
            )
            .bind(crate::auth::hash_secret(token))
            .bind(now()),
        )
        .await?
        .ok_or(AppError::NotFound("link"))?;
    Ok((r.file.with_url(), r.file_name))
}
