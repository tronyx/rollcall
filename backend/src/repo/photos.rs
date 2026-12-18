use crate::{
    db::{Db, Query, now, q},
    error::{AppError, AppResult},
    models::{Access, Photo, PhotoOwner, trim_opt},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

const COLUMNS: &str = "id, spool_id, filament_id, equipment_id, print_id, printer_id, dryer_id, \
                       content_type, size_bytes, original_name, caption, created_at";

/// Rows that belong to one owner: binds the six owner ids as $1 to $6.
const OWNER_MATCH: &str = "spool_id = $1 OR filament_id = $2 OR equipment_id = $3 \
                           OR print_id = $4 OR printer_id = $5 OR dryer_id = $6";

fn bind_owner(query: Query, owner: &PhotoOwner) -> Query {
    query
        .bind(owner.spool_id)
        .bind(owner.filament_id)
        .bind(owner.equipment_id)
        .bind(owner.print_id)
        .bind(owner.printer_id)
        .bind(owner.dryer_id)
}

/// A printer or a dryer: the things with at most one picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    Printer,
    Dryer,
}

impl Machine {
    fn table(self) -> &'static str {
        match self {
            Machine::Printer => "printers",
            Machine::Dryer => "dryers",
        }
    }

    fn column(self) -> &'static str {
        match self {
            Machine::Printer => "printer_id",
            Machine::Dryer => "dryer_id",
        }
    }

    /// The printer or dryer a photo owner names, if it names one.
    fn of(owner: &PhotoOwner) -> Option<(Machine, Uuid)> {
        match (owner.printer_id, owner.dryer_id) {
            (Some(id), None) => Some((Machine::Printer, id)),
            (None, Some(id)) => Some((Machine::Dryer, id)),
            _ => None,
        }
    }
}

#[derive(sqlx::FromRow)]
struct PhotoRow {
    #[sqlx(flatten)]
    photo: Photo,
    file_name: String,
}

/// What you may do with the photos of a spool, filament, piece of
/// equipment, print, printer or dryer: what you may do with the thing
/// itself. Not found if you can't see it.
async fn access(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<Access> {
    if owner.count() != 1 {
        return Err(AppError::BadRequest(
            "give exactly one of spool_id, filament_id, equipment_id, print_id, printer_id \
             or dryer_id"
                .into(),
        ));
    }
    if let Some((machine, id)) = Machine::of(owner) {
        // Printers and dryers are your own: seeing one is owning it.
        let mine: bool = pool
            .scalar(
                q(format!(
                    "SELECT EXISTS (SELECT 1 FROM {} WHERE id = $1 AND owner_id = $2)",
                    machine.table()
                ))
                .bind(id)
                .bind(me),
            )
            .await?;
        if !mine {
            return Err(AppError::NotFound(match machine {
                Machine::Printer => "printer",
                Machine::Dryer => "dryer",
            }));
        }
        return Ok(Access::Owner);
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
/// filament, equipment, print, printer or dryer only takes photos from its
/// owner.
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
    let (table, id) = if let Some((machine, id)) = Machine::of(owner) {
        (machine.table(), id)
    } else if let Some(id) = owner.spool_id {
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

/// Photos of one spool, filament, piece of equipment, print, printer or
/// dryer, oldest first.
pub async fn list(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<Vec<Photo>> {
    access(pool, me, owner).await?;
    let rows: Vec<Photo> = pool
        .all(bind_owner(
            q(format!(
                "SELECT {COLUMNS} FROM photos WHERE {OWNER_MATCH} ORDER BY created_at, id"
            )),
            owner,
        ))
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

/// The row for a new photo.
fn insert(
    id: Uuid,
    owner: &PhotoOwner,
    file_name: &str,
    content_type: &str,
    size: i32,
    original_name: Option<String>,
    caption: Option<String>,
) -> Query {
    q(r#"
    INSERT INTO photos (id, spool_id, filament_id, equipment_id, print_id, printer_id, dryer_id,
                        file_name, content_type, size_bytes, original_name, caption, created_at)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
    "#)
    .bind(id)
    .bind(owner.spool_id)
    .bind(owner.filament_id)
    .bind(owner.equipment_id)
    .bind(owner.print_id)
    .bind(owner.printer_id)
    .bind(owner.dryer_id)
    .bind(file_name)
    .bind(content_type)
    .bind(size)
    .bind(trim_opt(original_name))
    .bind(trim_opt(caption))
    .bind(now())
}

/// Writes the image as `<id>.<ext>` in `dir`. Returns the new photo's id
/// and the file's name.
async fn write_file(dir: &Path, bytes: &[u8], ext: &str) -> AppResult<(Uuid, String)> {
    let id = Uuid::now_v7();
    let file_name = format!("{id}.{ext}");
    let path = dir.join(&file_name);
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("saving {}: {e}", path.display())))?;
    Ok((id, file_name))
}

/// Saves the image as `<id>.<ext>` in `dir`, then records it. The owner must
/// exist (404 otherwise); the file is removed again if the insert fails. A
/// printer or dryer keeps one picture: see [`replace_machine_photo`].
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
    if owner.count() == 1 && owner.is_machine() {
        return replace_machine_photo(
            pool,
            me,
            dir,
            owner,
            bytes,
            content_type,
            ext,
            original_name,
            caption,
        )
        .await;
    }
    require_edit(pool, me, owner).await?;
    if let Some(account) = account_of(pool, owner).await? {
        let room = super::storage::room(pool, account).await?;
        super::storage::fits(room, bytes.len() as u64, account == me)?;
    }

    let (id, file_name) = write_file(dir, bytes, ext).await?;
    let size = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
    let inserted = pool
        .run(insert(
            id,
            owner,
            &file_name,
            content_type,
            size,
            original_name,
            caption,
        ))
        .await;
    if let Err(e) = inserted {
        let _ = tokio::fs::remove_file(dir.join(&file_name)).await;
        return Err(e.into());
    }
    Ok(fetch(pool, id).await?.0)
}

/// A printer or dryer of yours, the one `owner` names: a 400 for any other
/// owner or for both, a 404 for someone else's.
pub async fn check_machine(pool: &Db, me: Uuid, owner: &PhotoOwner) -> AppResult<()> {
    if !owner.is_machine() || owner.count() != 1 {
        return Err(AppError::BadRequest(
            "give a printer_id or a dryer_id".into(),
        ));
    }
    require_edit(pool, me, owner).await
}

/// Saves the picture of a printer or dryer (`owner` names exactly one of
/// your printers or dryers), replacing the one it had: in one transaction
/// the old row goes and the new one comes, with the printer or dryer locked
/// so two at once still leave one picture. The old file is removed after;
/// the new one is removed again if anything fails. The image must already
/// be checked (type and size).
#[allow(clippy::too_many_arguments)]
pub async fn replace_machine_photo(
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
    let (machine, machine_id) = Machine::of(owner)
        .filter(|_| owner.count() == 1)
        .ok_or_else(|| AppError::BadRequest("give a printer_id or a dryer_id".into()))?;
    let column = machine.column();
    if let Some(account) = account_of(pool, owner).await? {
        // The old picture's room comes back. (Added up here: the databases
        // don't agree on the type of a SUM.)
        let old: Vec<i32> = pool
            .column(
                q(format!("SELECT size_bytes FROM photos WHERE {column} = $1")).bind(machine_id),
            )
            .await?;
        let old: u64 = old.iter().map(|n| u64::try_from(*n).unwrap_or(0)).sum();
        let room = super::storage::room(pool, account)
            .await?
            .map(|left| left.saturating_add(old));
        super::storage::fits(room, bytes.len() as u64, account == me)?;
    }

    let (id, file_name) = write_file(dir, bytes, ext).await?;
    let size = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
    let swapped: AppResult<(Vec<String>, Photo)> = async {
        let mut tx = pool.begin_write().await?;
        // Holds the printer or dryer until the commit: a second picture
        // waits here and then replaces this one.
        let table = machine.table();
        tx.run(
            q(format!(
                "UPDATE {table} SET updated_at = updated_at WHERE id = $1 AND owner_id = $2"
            ))
            .bind(machine_id)
            .bind(me),
        )
        .await?;
        // (MySQL counts only changed rows, so the update can't say whether
        // it found it.)
        let still: bool = tx
            .scalar(
                q(format!(
                    "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1 AND owner_id = $2)"
                ))
                .bind(machine_id)
                .bind(me),
            )
            .await?;
        if !still {
            return Err(AppError::NotFound(match machine {
                Machine::Printer => "printer",
                Machine::Dryer => "dryer",
            }));
        }
        let old: Vec<String> = tx
            .column(q(format!("SELECT file_name FROM photos WHERE {column} = $1")).bind(machine_id))
            .await?;
        tx.run(q(format!("DELETE FROM photos WHERE {column} = $1")).bind(machine_id))
            .await?;
        tx.run(insert(
            id,
            owner,
            &file_name,
            content_type,
            size,
            original_name,
            caption,
        ))
        .await?;
        // Read before the commit: a picture right after this one may
        // already have replaced it by the time this answers.
        let saved: PhotoRow = tx
            .one(
                q(format!(
                    "SELECT {COLUMNS}, file_name FROM photos WHERE id = $1"
                ))
                .bind(id),
            )
            .await?;
        tx.commit().await?;
        Ok((old, saved.photo.with_url()))
    }
    .await;
    match swapped {
        Ok((old, photo)) => {
            remove_files(dir, &old).await;
            Ok(photo)
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(dir.join(&file_name)).await;
            Err(e)
        }
    }
}

/// The pictures of your printers or dryers: each one's id and the
/// picture's address, `/api/photos/{id}/file`.
pub async fn machine_photo_urls(
    pool: &Db,
    me: Uuid,
    machine: Machine,
) -> AppResult<HashMap<Uuid, String>> {
    let column = machine.column();
    let rows: Vec<(Uuid, Uuid)> = pool
        .all(
            q(format!(
                "SELECT p.{column}, p.id FROM photos p JOIN {} m ON m.id = p.{column} \
                 WHERE m.owner_id = $1",
                machine.table()
            ))
            .bind(me),
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|(owner, id)| (owner, format!("/api/photos/{id}/file")))
        .collect())
}

/// The address of one printer's or dryer's picture, if it has one.
pub async fn machine_photo_url(pool: &Db, machine: Machine, id: Uuid) -> AppResult<Option<String>> {
    let photo: Option<Uuid> = pool
        .scalar_opt(
            q(format!(
                "SELECT id FROM photos WHERE {} = $1",
                machine.column()
            ))
            .bind(id),
        )
        .await?;
    Ok(photo.map(|id| format!("/api/photos/{id}/file")))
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
/// piece of equipment, print, printer or dryer was deleted (the rows go with it). Returns how many.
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
        .column(bind_owner(
            q(format!("SELECT file_name FROM photos WHERE {OWNER_MATCH}")),
            owner,
        ))
        .await?)
}

/// Deletes your printer or dryer and gives back its picture's file names,
/// for the caller to remove. It holds the row the way
/// [`replace_machine_photo`] does, so a picture saved at the same moment is
/// either in the list or never saved; none is left behind.
pub async fn delete_machine(
    pool: &Db,
    me: Uuid,
    machine: Machine,
    id: Uuid,
) -> AppResult<Vec<String>> {
    let table = machine.table();
    let column = machine.column();
    let mut tx = pool.begin_write().await?;
    tx.run(
        q(format!(
            "UPDATE {table} SET updated_at = updated_at WHERE id = $1 AND owner_id = $2"
        ))
        .bind(id)
        .bind(me),
    )
    .await?;
    let files: Vec<String> = tx
        .column(q(format!("SELECT file_name FROM photos WHERE {column} = $1")).bind(id))
        .await?;
    let n = tx
        .run(
            q(format!(
                "DELETE FROM {table} WHERE id = $1 AND owner_id = $2"
            ))
            .bind(id)
            .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound(match machine {
            Machine::Printer => "printer",
            Machine::Dryer => "dryer",
        }));
    }
    tx.commit().await?;
    Ok(files)
}

/// Removes these files, ignoring any that are already gone.
pub async fn remove_files(dir: &Path, names: &[String]) {
    for name in names {
        let _ = tokio::fs::remove_file(dir.join(name)).await;
    }
}
