use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{Access, Photo, PhotoOwner, trim_opt},
};
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

const COLUMNS: &str = "id, spool_id, filament_id, equipment_id, print_id, content_type, size_bytes, \
                       original_name, caption, created_at";

#[derive(sqlx::FromRow)]
struct PhotoRow {
    #[sqlx(flatten)]
    photo: Photo,
    file_name: String,
}

/// What you may do with the photos of a spool, filament, piece of
/// equipment or print: what you may do with the thing itself. Not found if
/// you can't see it.
async fn access(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<Access> {
    if owner.count() != 1 {
        return Err(AppError::BadRequest(
            "give exactly one of spool_id, filament_id, equipment_id or print_id".into(),
        ));
    }
    if let Some(id) = owner.spool_id {
        return Ok(super::spools::access(pool, me, id).await?.0);
    }
    if let Some(id) = owner.filament_id {
        return super::filaments::access(pool, me, id).await;
    }
    if let Some(id) = owner.print_id {
        // Prints are your own: seeing one is owning it.
        super::prints::get(pool, me, id).await?;
        return Ok(Access::Owner);
    }
    let id = owner.equipment_id.unwrap_or_default();
    super::equipment::get(pool, me, id).await?;
    Ok(Access::Owner)
}

/// Adding or changing photos: an editor of a shared spool may; a
/// filament, equipment or print only takes photos from its owner.
async fn require_edit(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<()> {
    let access = access(pool, me, owner).await?;
    let ok = if owner.spool_id.is_some() {
        access.can_edit()
    } else {
        access == Access::Owner
    };
    if !ok {
        return Err(AppError::Forbidden(
            "You can look at these photos but not change them.".into(),
        ));
    }
    Ok(())
}

/// The account that owns the thing the photos are of: its storage is
/// what they take up, also when someone it's shared with adds one.
async fn account_of(pool: &Db, owner: &PhotoOwner) -> AppResult<Option<Uuid>> {
    let (table, id) = if let Some(id) = owner.spool_id {
        ("spools", id)
    } else if let Some(id) = owner.filament_id {
        ("filaments", id)
    } else if let Some(id) = owner.print_id {
        ("prints", id)
    } else {
        ("equipment", owner.equipment_id.unwrap_or_default())
    };
    Ok(pool
        .scalar_opt::<Option<Uuid>>(
            q(format!("SELECT owner_id FROM {table} WHERE id = $1")).bind(id),
        )
        .await?
        .flatten())
}

/// Photos of one spool, filament, piece of equipment or print, oldest first.
pub async fn list(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<Vec<Photo>> {
    access(pool, me, owner).await?;
    let rows: Vec<Photo> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM photos \
                 WHERE spool_id = $1 OR filament_id = $2 OR equipment_id = $3 OR print_id = $4 \
                 ORDER BY created_at, id"
            ))
            .bind(owner.spool_id)
            .bind(owner.filament_id)
            .bind(owner.equipment_id)
            .bind(owner.print_id),
        )
        .await?;
    Ok(rows.into_iter().map(Photo::with_url).collect())
}

/// A photo you can see, with its file name.
pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<(Photo, String)> {
    let found = fetch(pool, id).await?;
    access(pool, me, &found.0.owner()).await?;
    Ok(found)
}

async fn fetch(pool: &Db, id: Uuid) -> AppResult<(Photo, String)> {
    let row: PhotoRow = pool
        .opt(
            q(format!(
                "SELECT {COLUMNS}, file_name FROM photos WHERE id = $1"
            ))
            .bind(id),
        )
        .await?
        .ok_or(AppError::NotFound("photo"))?;
    Ok((row.photo.with_url(), row.file_name))
}

/// Saves the image as `<id>.<ext>` in `dir`, then records it. The owner must
/// exist (404 otherwise); the file is removed again if the insert fails.
#[allow(clippy::too_many_arguments)]
pub async fn add(
    pool: &Db,
    me: Uuid,
    dir: &Path,
    owner: &PhotoOwner,
    bytes: &[u8],
    content_type: &str,
    ext: &str,
    original_name: Option<String>,
    caption: Option<String>,
) -> AppResult<Photo> {
    require_edit(pool, me, owner).await?;
    if let Some(account) = account_of(pool, owner).await? {
        let room = super::storage::room(pool, account).await?;
        super::storage::fits(room, bytes.len() as u64, account == me)?;
    }

    let id = Uuid::now_v7();
    let file_name = format!("{id}.{ext}");
    let path = dir.join(&file_name);
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("saving {}: {e}", path.display())))?;
    let size = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
    let inserted = pool
        .run(
            q(r#"
        INSERT INTO photos (id, spool_id, filament_id, equipment_id, file_name, content_type,
                            size_bytes, original_name, caption, created_at, print_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        "#)
            .bind(id)
            .bind(owner.spool_id)
            .bind(owner.filament_id)
            .bind(owner.equipment_id)
            .bind(file_name)
            .bind(content_type)
            .bind(size)
            .bind(trim_opt(original_name))
            .bind(trim_opt(caption))
            .bind(now())
            .bind(owner.print_id),
        )
        .await;
    if let Err(e) = inserted {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(e.into());
    }
    Ok(fetch(pool, id).await?.0)
}

pub async fn set_caption(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    caption: Option<String>,
) -> AppResult<Photo> {
    require_edit(pool, me, &get(pool, me, id).await?.0.owner()).await?;
    let n = pool
        .run(
            q("UPDATE photos SET caption = $2 WHERE id = $1")
                .bind(id)
                .bind(trim_opt(caption)),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("photo"));
    }
    Ok(fetch(pool, id).await?.0)
}

/// Deletes the row, then the file. A file that's already gone is fine.
pub async fn delete(pool: &Db, me: Uuid, dir: &Path, id: Uuid) -> AppResult<()> {
    require_edit(pool, me, &get(pool, me, id).await?.0.owner()).await?;
    let file_name: String = pool
        .scalar_opt(q("SELECT file_name FROM photos WHERE id = $1").bind(id))
        .await?
        .ok_or(AppError::NotFound("photo"))?;
    pool.run(q("DELETE FROM photos WHERE id = $1").bind(id))
        .await?;
    let _ = tokio::fs::remove_file(dir.join(file_name)).await;
    Ok(())
}

/// Removes files in `dir` that no photo row names: left behind when a spool,
/// piece of equipment or print was deleted (the rows go with it). Returns how many.
pub async fn remove_orphan_files(pool: &Db, dir: &Path) -> anyhow::Result<usize> {
    let known: HashSet<String> = pool
        .column::<String>(q("SELECT file_name FROM photos"))
        .await?
        .into_iter()
        .collect();
    let mut removed = 0;
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only files this app could have written: "<uuid>.<ext>".
        let ours = name
            .split_once('.')
            .is_some_and(|(stem, _)| Uuid::parse_str(stem).is_ok());
        if ours && !known.contains(&name) && entry.file_type().await?.is_file() {
            tokio::fs::remove_file(entry.path()).await?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// The files of one owner's photos, read before deleting the owner so they
/// can be removed after the rows cascade away.
pub async fn file_names(pool: &Db, owner: &PhotoOwner) -> AppResult<Vec<String>> {
    Ok(pool
        .column(
            q("SELECT file_name FROM photos \
               WHERE spool_id = $1 OR filament_id = $2 OR equipment_id = $3 OR print_id = $4")
            .bind(owner.spool_id)
            .bind(owner.filament_id)
            .bind(owner.equipment_id)
            .bind(owner.print_id),
        )
        .await?)
}

/// Removes these files, ignoring any that are already gone.
pub async fn remove_files(dir: &Path, names: &[String]) {
    for name in names {
        let _ = tokio::fs::remove_file(dir.join(name)).await;
    }
}
