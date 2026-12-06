//! Adding, changing and deleting models, one at a time or many at once.

use super::{MAX_TAG_CHARS, MAX_TAGS, NewFile, dir, row, summary};
use crate::{
    db::{Db, Tx, now, q},
    error::{AppError, AppResult},
    models::{LibraryModel, ModelBatch, SaveModel, UploadDuplicate, trim_opt},
};
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

/// Tags are kept lowercase and short.
pub(super) fn clean_tag(t: &str) -> Option<String> {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t
        .trim_matches(|c: char| c == '#' || c == ',')
        .to_lowercase();
    (!t.is_empty()).then(|| t.chars().take(MAX_TAG_CHARS).collect())
}

fn clean_tags(tags: &[String]) -> AppResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.iter().filter_map(|t| clean_tag(t)) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.len() > MAX_TAGS {
        return Err(AppError::BadRequest(format!(
            "a model can have up to {MAX_TAGS} tags"
        )));
    }
    Ok(out)
}

fn limit(field: &str, v: Option<String>, max: usize) -> AppResult<Option<String>> {
    let v = trim_opt(v);
    if v.as_ref().is_some_and(|s| s.chars().count() > max) {
        return Err(AppError::BadRequest(format!(
            "{field} can be up to {max} characters"
        )));
    }
    Ok(v)
}

fn clean_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(AppError::BadRequest("give the model a name".into()));
    }
    Ok(n.chars().take(300).collect())
}

/// A parent must be another of your models, and not one of this model's parts.
async fn check_parent(pool: &Db, me: Uuid, id: Uuid, parent: Option<Uuid>) -> AppResult<()> {
    let Some(mut cur) = parent else {
        return Ok(());
    };
    for _ in 0..100 {
        if cur == id {
            return Err(AppError::BadRequest(
                "a model can't be a part of itself or of its own parts".into(),
            ));
        }
        let next: Option<Option<Uuid>> = pool
            .scalar_opt(
                q("SELECT parent_id FROM models WHERE id = $1 AND owner_id = $2")
                    .bind(cur)
                    .bind(me),
            )
            .await?;
        match next {
            None if cur == parent.unwrap_or_default() => {
                return Err(AppError::BadRequest(
                    "that parent model doesn't exist".into(),
                ));
            }
            None | Some(None) => return Ok(()),
            Some(Some(p)) => cur = p,
        }
    }
    Ok(())
}

async fn set_tags(tx: &mut Tx, id: Uuid, tags: &[String]) -> AppResult<()> {
    tx.run(q("DELETE FROM model_tags WHERE model_id = $1").bind(id))
        .await?;
    for t in tags {
        tx.run(
            q("INSERT INTO model_tags (model_id, tag) VALUES ($1, $2)")
                .bind(id)
                .bind(t),
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn insert_files(tx: &mut Tx, model_id: Uuid, files: &[NewFile]) -> AppResult<()> {
    for f in files {
        tx.run(
            q(r#"
            INSERT INTO model_files (id, model_id, source, file_name, original_name, format,
                                     size_bytes, sha256, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#)
            .bind(Uuid::now_v7())
            .bind(model_id)
            .bind(f.source)
            .bind(f.file_name.clone())
            .bind(f.original_name.chars().take(1000).collect::<String>())
            .bind(f.format)
            .bind(i64::try_from(f.size).unwrap_or(i64::MAX))
            .bind(f.sha256.clone())
            .bind(now()),
        )
        .await?;
    }
    Ok(())
}

/// A new model holding `files`, with `thumbnail` (a file in the models
/// folder) if there is one.
pub async fn create(
    pool: &Db,
    me: Uuid,
    name: &str,
    files: &[NewFile],
    thumbnail: Option<String>,
    library_path: Option<String>,
) -> AppResult<Uuid> {
    let id = Uuid::now_v7();
    let mut tx = pool.begin().await?;
    let t = now();
    tx.run(
        q(r#"
        INSERT INTO models (id, owner_id, name, thumbnail, library_path, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $6)
        "#)
        .bind(id)
        .bind(me)
        .bind(clean_name(name)?)
        .bind(thumbnail)
        .bind(library_path)
        .bind(t),
    )
    .await?;
    insert_files(&mut tx, id, files).await?;
    tx.commit().await?;
    Ok(id)
}

/// Adds files to one of your models. When it has no picture yet and
/// `thumbnail` is given, that becomes its picture; otherwise the caller's
/// thumbnail file is removed.
pub async fn add_files(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    id: Uuid,
    files: &[NewFile],
    thumbnail: Option<String>,
) -> AppResult<()> {
    let r = row(pool, me, id).await?;
    let mut tx = pool.begin().await?;
    insert_files(&mut tx, id, files).await?;
    let use_thumb = r.thumbnail.is_none() && thumbnail.is_some();
    if use_thumb {
        tx.run(
            q("UPDATE models SET thumbnail = $2, updated_at = $3 WHERE id = $1")
                .bind(id)
                .bind(thumbnail.clone())
                .bind(now()),
        )
        .await?;
    } else {
        tx.run(
            q("UPDATE models SET updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now()),
        )
        .await?;
    }
    tx.commit().await?;
    if !use_thumb && let Some(t) = thumbnail {
        let _ = tokio::fs::remove_file(dir(uploads).join(t)).await;
    }
    Ok(())
}

/// Your models that a new model named `name` holding files with these
/// contents would repeat: one with a file of the same contents, or one with
/// the same name (ignoring case).
pub async fn upload_duplicates(
    pool: &Db,
    me: Uuid,
    name: &str,
    hashes: &[&str],
) -> AppResult<Vec<UploadDuplicate>> {
    #[derive(sqlx::FromRow)]
    struct Hit {
        id: Uuid,
        name: String,
        original_name: String,
    }
    let mut found: Vec<UploadDuplicate> = Vec::new();
    fn entry<'a>(
        found: &'a mut Vec<UploadDuplicate>,
        id: Uuid,
        name: &str,
    ) -> &'a mut UploadDuplicate {
        let i = match found.iter().position(|d| d.id == id) {
            Some(i) => i,
            None => {
                found.push(UploadDuplicate {
                    id,
                    name: name.to_string(),
                    same_file: false,
                    same_name: false,
                    files: Vec::new(),
                    in_library_folder: false,
                });
                found.len() - 1
            }
        };
        &mut found[i]
    }
    let mut seen = HashSet::new();
    for h in hashes.iter().filter(|h| seen.insert(**h)) {
        let hits: Vec<Hit> = pool
            .all(
                q("SELECT m.id, m.name, f.original_name FROM model_files f \
                   JOIN models m ON m.id = f.model_id \
                   WHERE m.owner_id = $1 AND f.sha256 = $2 ORDER BY m.created_at, f.original_name")
                .bind(me)
                .bind(h.to_string()),
            )
            .await?;
        for hit in hits {
            let d = entry(&mut found, hit.id, &hit.name);
            d.same_file = true;
            if !d.files.contains(&hit.original_name) {
                d.files.push(hit.original_name);
            }
        }
    }
    let named: Vec<(Uuid, String)> = pool
        .all::<(Uuid, String)>(
            q(
                "SELECT id, name FROM models WHERE owner_id = $1 AND lower(name) = lower($2) \
               ORDER BY created_at",
            )
            .bind(me)
            .bind(name.trim().to_string()),
        )
        .await?;
    for (id, n) in named {
        entry(&mut found, id, &n).same_name = true;
    }
    for d in &mut found {
        d.in_library_folder = pool
            .scalar::<i64>(
                q("SELECT count(*) FROM model_files WHERE model_id = $1 AND source = 'library'")
                    .bind(d.id),
            )
            .await?
            > 0;
    }
    Ok(found)
}

/// `name`, or `name (2)`, `name (3)` and so on: the first that none of
/// your models has.
pub async fn free_name(pool: &Db, me: Uuid, name: &str) -> AppResult<String> {
    let base = name.trim();
    let taken = |n: String| async move {
        pool.scalar::<i64>(
            q("SELECT count(*) FROM models WHERE owner_id = $1 AND lower(name) = lower($2)")
                .bind(me)
                .bind(n),
        )
        .await
    };
    if taken(base.to_string()).await? == 0 {
        return Ok(base.to_string());
    }
    for i in 2..1000 {
        let n = format!("{base} ({i})");
        if taken(n.clone()).await? == 0 {
            return Ok(n);
        }
    }
    Ok(format!("{base} ({})", Uuid::now_v7().simple()))
}

/// Puts `files` in place of a model's uploaded files, keeping its name,
/// details, tags, parts and prints. Its picture stays; `thumbnail` becomes
/// it only when it has none. A model with files from the library folder
/// can't be replaced this way: those change in the folder.
pub async fn replace_files(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    id: Uuid,
    files: &[NewFile],
    thumbnail: Option<String>,
) -> AppResult<()> {
    let r = row(pool, me, id).await?;
    let library_files = pool
        .scalar::<i64>(
            q("SELECT count(*) FROM model_files WHERE model_id = $1 AND source = 'library'")
                .bind(id),
        )
        .await?;
    if library_files > 0 {
        return Err(AppError::BadRequest(format!(
            "{} has files from the library folder; replace them there instead",
            r.name
        )));
    }
    let old: Vec<String> = pool
        .column(
            q("SELECT file_name FROM model_files WHERE model_id = $1 AND source = 'upload'")
                .bind(id),
        )
        .await?;
    let use_thumb = r.thumbnail.is_none() && thumbnail.is_some();
    let mut tx = pool.begin().await?;
    tx.run(q("DELETE FROM model_files WHERE model_id = $1").bind(id))
        .await?;
    insert_files(&mut tx, id, files).await?;
    tx.run(
        q("UPDATE models SET thumbnail = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(if use_thumb {
                thumbnail.clone()
            } else {
                r.thumbnail.clone()
            })
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    remove_files(uploads, &old).await;
    if !use_thumb && let Some(t) = thumbnail {
        let _ = tokio::fs::remove_file(dir(uploads).join(t)).await;
    }
    Ok(())
}

pub async fn update(pool: &Db, me: Uuid, id: Uuid, body: SaveModel) -> AppResult<LibraryModel> {
    row(pool, me, id).await?;
    let name = clean_name(&body.name)?;
    let source_url = limit("the source link", body.source_url, 2000)?;
    if let Some(u) = &source_url
        && !crate::models::is_web_link(u)
    {
        return Err(AppError::BadRequest(
            "the source link must start with http:// or https://".into(),
        ));
    }
    let designer = limit("the designer", body.designer, 200)?;
    let license = limit("the license", body.license, 100)?;
    let notes = limit("the notes", body.notes, 20_000)?;
    let tags = clean_tags(&body.tags)?;
    check_parent(pool, me, id, body.parent_id).await?;
    let mut tx = pool.begin().await?;
    tx.run(
        q(r#"
        UPDATE models SET name = $2, designer = $3, source_url = $4, license = $5, notes = $6,
                          parent_id = $7, updated_at = $8
        WHERE id = $1
        "#)
        .bind(id)
        .bind(name)
        .bind(designer)
        .bind(source_url)
        .bind(license)
        .bind(notes)
        .bind(body.parent_id)
        .bind(now()),
    )
    .await?;
    set_tags(&mut tx, id, &tags).await?;
    tx.commit().await?;
    summary(pool, me, id).await
}

/// The files on disk that belong to these models (uploads and thumbnails).
pub(super) async fn own_files(pool: &Db, ids: &[Uuid]) -> AppResult<Vec<String>> {
    let mut names = Vec::new();
    for id in ids {
        names.extend(
            pool.column::<String>(
                q("SELECT file_name FROM model_files WHERE model_id = $1 AND source = 'upload'")
                    .bind(*id),
            )
            .await?,
        );
        if let Some(t) = pool
            .scalar_opt::<Option<String>>(q("SELECT thumbnail FROM models WHERE id = $1").bind(*id))
            .await?
            .flatten()
        {
            names.push(t);
        }
    }
    Ok(names)
}

pub(super) async fn remove_files(uploads: &Path, names: &[String]) {
    let d = dir(uploads);
    for n in names {
        let _ = tokio::fs::remove_file(d.join(n)).await;
    }
}

/// Deletes a model and its uploaded files. Files from the library folder
/// stay where they are. Its parts lose their parent.
pub async fn delete(pool: &Db, me: Uuid, uploads: &Path, id: Uuid) -> AppResult<()> {
    row(pool, me, id).await?;
    let names = own_files(pool, &[id]).await?;
    let mut tx = pool.begin().await?;
    tx.run(
        q("UPDATE models SET parent_id = NULL WHERE parent_id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?;
    tx.run(q("DELETE FROM models WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    remove_files(uploads, &names).await;
    Ok(())
}

/// One change to many of your models. Returns how many changed.
pub async fn batch(pool: &Db, me: Uuid, uploads: &Path, b: &ModelBatch) -> AppResult<usize> {
    if b.ids.is_empty() {
        return Ok(0);
    }
    if b.ids.len() > 5000 {
        return Err(AppError::BadRequest("pick up to 5000 models".into()));
    }
    let mut mine = Vec::new();
    for id in &b.ids {
        if row(pool, me, *id).await.is_ok() && !mine.contains(id) {
            mine.push(*id);
        }
    }
    if b.delete {
        for id in &mine {
            delete(pool, me, uploads, *id).await?;
        }
        return Ok(mine.len());
    }
    let add = clean_tags(&b.add_tags)?;
    let remove = clean_tags(&b.remove_tags)?;
    let designer = b
        .designer
        .clone()
        .map(|d| limit("the designer", Some(d), 200))
        .transpose()?;
    let license = b
        .license
        .clone()
        .map(|d| limit("the license", Some(d), 100))
        .transpose()?;
    let mut tx = pool.begin().await?;
    for id in &mine {
        for t in &remove {
            tx.run(
                q("DELETE FROM model_tags WHERE model_id = $1 AND tag = $2")
                    .bind(*id)
                    .bind(t),
            )
            .await?;
        }
        for t in &add {
            let has: Option<String> = tx
                .scalar_opt(
                    q("SELECT tag FROM model_tags WHERE model_id = $1 AND tag = $2")
                        .bind(*id)
                        .bind(t),
                )
                .await?;
            if has.is_none() {
                tx.run(
                    q("INSERT INTO model_tags (model_id, tag) VALUES ($1, $2)")
                        .bind(*id)
                        .bind(t),
                )
                .await?;
            }
        }
        if let Some(d) = &designer {
            tx.run(
                q("UPDATE models SET designer = $2 WHERE id = $1")
                    .bind(*id)
                    .bind(d.clone()),
            )
            .await?;
        }
        if let Some(l) = &license {
            tx.run(
                q("UPDATE models SET license = $2 WHERE id = $1")
                    .bind(*id)
                    .bind(l.clone()),
            )
            .await?;
        }
        tx.run(
            q("UPDATE models SET updated_at = $2 WHERE id = $1")
                .bind(*id)
                .bind(now()),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(mine.len())
}
