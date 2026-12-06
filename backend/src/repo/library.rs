//! The model library: your STL, 3MF, OBJ and STEP files, grouped into
//! models with a designer, license, tags and a picture.
//!
//! Uploaded files live in `UPLOAD_DIR/models` as `<uuid>.<format>`; files a
//! scan found stay where they are in the library folder, and only their
//! path is kept.

use super::{contains_pattern, page::Page};
use crate::{
    db::{Db, Dec, Tx, ilike, now, q},
    error::{AppError, AppResult},
    jobs::Progress,
    model_files,
    models::{
        DuplicateFile, DuplicateFiles, FacetCount, LibraryModel, LibraryModelDetail, LibraryScan,
        ModelBatch, ModelFacets, ModelFile, ModelFilter, OpenLink, SaveModel, UploadDuplicate,
        trim_opt,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Where uploaded model files and thumbnails are kept.
pub fn dir(uploads: &Path) -> PathBuf {
    uploads.join("models")
}

const MAX_TAGS: usize = 50;
const MAX_TAG_CHARS: usize = 60;

#[derive(sqlx::FromRow)]
struct ModelRow {
    id: Uuid,
    name: String,
    designer: Option<String>,
    source_url: Option<String>,
    license: Option<String>,
    notes: Option<String>,
    parent_id: Option<Uuid>,
    library_path: Option<String>,
    thumbnail: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

const MODEL_COLUMNS: &str = "m.id, m.name, m.designer, m.source_url, m.license, m.notes, \
    m.parent_id, m.library_path, m.thumbnail, m.created_at, m.updated_at";

/// A model's files of one format, counted and sized by the database.
#[derive(sqlx::FromRow)]
struct FileStat {
    model_id: Uuid,
    format: String,
    files: i64,
    #[sqlx(try_from = "Dec")]
    bytes: Decimal,
}

#[derive(sqlx::FromRow)]
struct TagRow {
    model_id: Uuid,
    tag: String,
}

/// A file to add to a model, already in place on disk.
#[derive(Debug, Clone)]
pub struct NewFile {
    /// `upload` or `library`.
    pub source: &'static str,
    /// In the models folder, or relative to the library folder.
    pub file_name: String,
    pub original_name: String,
    pub format: &'static str,
    pub size: u64,
    pub sha256: String,
}

/// `$2, $3, ...` for `n` ids bound after one other value.
fn id_marks(n: usize) -> String {
    (0..n)
        .map(|i| format!("${}", i + 2))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Fills in counts, sizes, formats and tags for these rows: read for these
/// models only, and added up by the database.
async fn finish(pool: &Db, me: Uuid, rows: Vec<ModelRow>) -> AppResult<Vec<LibraryModel>> {
    let mut sizes: HashMap<Uuid, (i64, i64, Vec<String>)> = HashMap::new();
    let mut printed: HashMap<Uuid, i64> = HashMap::new();
    let mut tag_map: HashMap<Uuid, Vec<String>> = HashMap::new();
    #[derive(sqlx::FromRow)]
    struct PrintCount {
        model_id: Uuid,
        n: i64,
    }
    // A few hundred at a time keeps each statement's values well within
    // what every database takes.
    for chunk in rows.chunks(500) {
        let marks = id_marks(chunk.len());
        let with_ids = |sql: String| {
            let mut query = q(sql).bind(me);
            for r in chunk {
                query = query.bind(r.id);
            }
            query
        };
        let stats: Vec<FileStat> = pool
            .all(with_ids(format!(
                "SELECT f.model_id, f.format, count(*) AS files, sum(f.size_bytes) AS bytes \
                 FROM model_files f JOIN models m ON m.id = f.model_id \
                 WHERE m.owner_id = $1 AND f.model_id IN ({marks}) \
                 GROUP BY f.model_id, f.format"
            )))
            .await?;
        for s in stats {
            let e = sizes.entry(s.model_id).or_default();
            e.0 += s.files;
            e.1 += i64::try_from(s.bytes.trunc()).unwrap_or(i64::MAX);
            e.2.push(s.format);
        }
        let tags: Vec<TagRow> = pool
            .all(with_ids(format!(
                "SELECT t.model_id, t.tag FROM model_tags t \
                 JOIN models m ON m.id = t.model_id \
                 WHERE m.owner_id = $1 AND t.model_id IN ({marks}) ORDER BY t.tag"
            )))
            .await?;
        for t in tags {
            tag_map.entry(t.model_id).or_default().push(t.tag);
        }
        let counts: Vec<PrintCount> = pool
            .all(with_ids(format!(
                "SELECT model_id, count(*) AS n FROM prints \
                 WHERE owner_id = $1 AND model_id IN ({marks}) AND NOT awaiting_print \
                 GROUP BY model_id"
            )))
            .await?;
        printed.extend(counts.into_iter().map(|p| (p.model_id, p.n)));
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let (file_count, size_bytes, mut formats) = sizes.remove(&r.id).unwrap_or_default();
            formats.sort();
            LibraryModel {
                thumbnail_url: r.thumbnail.as_deref().map(|t| {
                    let v = t.split('.').next().unwrap_or(t);
                    format!("/api/models/{}/thumbnail?v={v}", r.id)
                }),
                tags: tag_map.remove(&r.id).unwrap_or_default(),
                formats,
                file_count,
                size_bytes,
                print_count: printed.get(&r.id).copied().unwrap_or_default(),
                id: r.id,
                name: r.name,
                designer: r.designer,
                source_url: r.source_url,
                license: r.license,
                notes: r.notes,
                parent_id: r.parent_id,
                library_path: r.library_path,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect())
}

/// The most models one answer holds, and how many it holds when the
/// request gives no `limit`.
pub const MAX_PAGE: i64 = 5000;

/// One matching model, as little of it as putting them in order needs.
#[derive(sqlx::FromRow)]
struct ModelKey {
    id: Uuid,
    name: String,
    created_at: DateTime<Utc>,
    #[sqlx(try_from = "Dec")]
    size_bytes: Decimal,
}

/// The ids of your models that match, sorted.
async fn matching(pool: &Db, me: Uuid, f: &ModelFilter) -> AppResult<Vec<Uuid>> {
    let pattern = f.q.as_deref().and_then(contains_pattern);
    let tag = f.tag.as_deref().and_then(clean_tag);
    let designer = trim_opt(f.designer.clone()).map(|d| d.to_lowercase());
    let license = trim_opt(f.license.clone()).map(|d| d.to_lowercase());
    let format = trim_opt(f.format.clone()).map(|d| d.to_lowercase());
    let sql = format!(
        r#"
        SELECT m.id, m.name, m.created_at,
               coalesce((SELECT sum(sf.size_bytes) FROM model_files sf
                         WHERE sf.model_id = m.id), 0) AS size_bytes
        FROM models m
        WHERE m.owner_id = $1
          AND ($2 IS NULL
               OR {name_like}
               OR {designer_like}
               OR {notes_like}
               OR EXISTS (SELECT 1 FROM model_tags t WHERE t.model_id = m.id AND {tag_like})
               OR EXISTS (SELECT 1 FROM model_files mf
                          WHERE mf.model_id = m.id AND {file_like}))
          AND ($3 IS NULL OR EXISTS (SELECT 1 FROM model_tags t
                                     WHERE t.model_id = m.id AND t.tag = $3))
          AND ($4 IS NULL OR lower(m.designer) = $4)
          AND ($5 IS NULL OR lower(m.license) = $5)
          AND ($6 IS NULL OR EXISTS (SELECT 1 FROM model_files mf
                                     WHERE mf.model_id = m.id AND mf.format = $6))
          AND ($7 IS NULL OR m.parent_id = $7)
        "#,
        name_like = ilike("m.name", "$2"),
        designer_like = ilike("coalesce(m.designer, '')", "$2"),
        notes_like = ilike("coalesce(m.notes, '')", "$2"),
        tag_like = ilike("t.tag", "$2"),
        file_like = ilike("mf.original_name", "$2"),
    );
    let mut keys: Vec<ModelKey> = pool
        .all(
            q(sql)
                .bind(me)
                .bind(pattern)
                .bind(tag)
                .bind(designer)
                .bind(license)
                .bind(format)
                .bind(f.parent_id),
        )
        .await?;
    // Sorted here, so names sort the same on every database.
    match f.sort.as_deref().unwrap_or("name") {
        "newest" => keys.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id))),
        "oldest" => keys.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id))),
        "size" => keys.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.id.cmp(&b.id))),
        _ => keys.sort_by_cached_key(|k| (k.name.to_lowercase(), k.id)),
    }
    Ok(keys.into_iter().map(|k| k.id).collect())
}

/// These models of yours, as the list shows them, in the order of `ids`.
async fn by_ids(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<Vec<LibraryModel>> {
    let mut rows: Vec<ModelRow> = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(500) {
        let mut query = q(format!(
            "SELECT {MODEL_COLUMNS} FROM models m WHERE m.owner_id = $1 AND m.id IN ({})",
            id_marks(chunk.len())
        ))
        .bind(me);
        for id in chunk {
            query = query.bind(*id);
        }
        rows.extend(pool.all::<ModelRow>(query).await?);
    }
    let mut found: HashMap<Uuid, LibraryModel> = finish(pool, me, rows)
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
}

/// `GET /api/models`: a page of your models, filtered and sorted. Only the
/// page's own models are read in full; which ones they are comes from a
/// narrow read of the matching ones. A cursor names the model the last
/// page ended on.
pub async fn page(
    pool: &Db,
    me: Uuid,
    f: &ModelFilter,
    limit: Option<i64>,
    cursor: Option<&str>,
) -> AppResult<Page<LibraryModel>> {
    let limit = super::page::size(limit, MAX_PAGE, MAX_PAGE) as usize;
    let ids = matching(pool, me, f).await?;
    let start = super::page::start_after(cursor, ids.iter().copied())?;
    let end = (start + limit).min(ids.len());
    let items = by_ids(pool, me, &ids[start..end]).await?;
    let next_cursor = match ids[start..end].last() {
        Some(last) if end < ids.len() => Some(super::page::after_id(*last, end)),
        _ => None,
    };
    Ok(Page {
        items,
        next_cursor,
        total: Some(ids.len() as i64),
    })
}

/// Your models, filtered and sorted: the first [`MAX_PAGE`] of them.
pub async fn list(pool: &Db, me: Uuid, f: &ModelFilter) -> AppResult<Vec<LibraryModel>> {
    Ok(page(pool, me, f, None, None).await?.items)
}

async fn row(pool: &Db, me: Uuid, id: Uuid) -> AppResult<ModelRow> {
    pool.opt(
        q(format!(
            "SELECT {MODEL_COLUMNS} FROM models m WHERE m.id = $1 AND m.owner_id = $2"
        ))
        .bind(id)
        .bind(me),
    )
    .await?
    .ok_or(AppError::NotFound("model"))
}

/// One of your models, as the list shows it.
pub async fn summary(pool: &Db, me: Uuid, id: Uuid) -> AppResult<LibraryModel> {
    let r = row(pool, me, id).await?;
    Ok(finish(pool, me, vec![r]).await?.remove(0))
}

/// One of your models with its files, parent and parts.
pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<LibraryModelDetail> {
    let model = summary(pool, me, id).await?;
    let files: Vec<ModelFile> = pool
        .all(
            q("SELECT id, model_id, source, original_name, format, size_bytes, sha256, created_at \
               FROM model_files WHERE model_id = $1 ORDER BY lower(original_name), id")
            .bind(id),
        )
        .await?;
    let parent_name = match model.parent_id {
        Some(p) => {
            pool.scalar_opt::<String>(
                q("SELECT name FROM models WHERE id = $1 AND owner_id = $2")
                    .bind(p)
                    .bind(me),
            )
            .await?
        }
        None => None,
    };
    let children = list(
        pool,
        me,
        &ModelFilter {
            parent_id: Some(id),
            ..Default::default()
        },
    )
    .await?;
    Ok(LibraryModelDetail {
        model,
        parent_name,
        files: files.into_iter().map(ModelFile::with_url).collect(),
        children,
    })
}

/// Tags are kept lowercase and short.
fn clean_tag(t: &str) -> Option<String> {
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

async fn insert_files(tx: &mut Tx, model_id: Uuid, files: &[NewFile]) -> AppResult<()> {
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
async fn own_files(pool: &Db, ids: &[Uuid]) -> AppResult<Vec<String>> {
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

async fn remove_files(uploads: &Path, names: &[String]) {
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
               f.sha256, f.created_at, f.file_name \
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

/// The tags, designers and licenses you've used, most used first.
pub async fn facets(pool: &Db, me: Uuid) -> AppResult<ModelFacets> {
    let tags: Vec<FacetCount> = pool
        .all(
            q("SELECT t.tag AS name, count(*) AS count FROM model_tags t \
               JOIN models m ON m.id = t.model_id WHERE m.owner_id = $1 \
               GROUP BY t.tag ORDER BY count(*) DESC, t.tag")
            .bind(me),
        )
        .await?;
    let column = |c: &str| {
        q(format!(
            "SELECT min({c}) AS name, count(*) AS count FROM models \
             WHERE owner_id = $1 AND {c} IS NOT NULL GROUP BY lower({c}) \
             ORDER BY count(*) DESC, lower({c})"
        ))
        .bind(me)
    };
    Ok(ModelFacets {
        tags,
        designers: pool.all(column("designer")).await?,
        licenses: pool.all(column("license")).await?,
    })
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

/// Refuses a library folder that isn't there, saying how to set one.
pub async fn library_folder(root: &Path) -> AppResult<()> {
    let meta = tokio::fs::metadata(root).await;
    if !meta.as_ref().is_ok_and(|m| m.is_dir()) {
        return Err(AppError::BadRequest(format!(
            "the library folder ({}) doesn't exist. Set LIBRARY_DIR and mount your models there.",
            root.display()
        )));
    }
    Ok(())
}

/// Looks through the library folder: new models and files are added to
/// your library, and files that are gone are dropped. A model's files are
/// only read when they're new.
///
/// It runs as a background job: `progress` is told how many of the new
/// files are read, and a cancelled scan stops between two models, keeping
/// the ones it already added (the next scan goes on from there).
pub async fn scan(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    root: &Path,
    progress: &Progress,
) -> AppResult<LibraryScan> {
    library_folder(root).await?;
    progress.say("Looking through the library folder");
    let root_buf = root.to_path_buf();
    let found = tokio::task::spawn_blocking(move || model_files::walk_library(&root_buf))
        .await
        .map_err(anyhow::Error::from)??;

    // What's already known: every account's, so two admins scanning don't
    // add the same folder twice.
    #[derive(sqlx::FromRow)]
    struct Known {
        id: Uuid,
        file_name: String,
        model_id: Uuid,
    }
    let known: Vec<Known> = pool
        .all(q(
            "SELECT id, file_name, model_id FROM model_files WHERE source = 'library'",
        ))
        .await?;
    #[derive(sqlx::FromRow)]
    struct KnownModel {
        id: Uuid,
        library_path: String,
    }
    let models: Vec<KnownModel> = pool
        .all(q(
            "SELECT id, library_path FROM models WHERE library_path IS NOT NULL",
        ))
        .await?;
    let by_path: HashMap<String, &KnownModel> =
        models.iter().map(|m| (m.library_path.clone(), m)).collect();
    let known_files: HashSet<&str> = known.iter().map(|k| k.file_name.as_str()).collect();
    let on_disk: HashSet<&str> = found
        .iter()
        .flat_map(|f| f.files.iter().map(String::as_str))
        .collect();

    let mut out = LibraryScan::default();
    let is_new = |p: &&String| !known_files.contains(p.as_str());
    let total: u64 = found
        .iter()
        .map(|f| f.files.iter().filter(is_new).count() as u64)
        .sum();
    let mut read = 0u64;
    progress.phase("Reading new files", total);
    for f in &found {
        let new: Vec<&String> = f.files.iter().filter(is_new).collect();
        if new.is_empty() {
            continue;
        }
        // Between two models nothing is half done.
        progress.check()?;
        progress.say(format!("Reading {}", f.name));
        let (files, problems) = read_new(root, &new, progress, read, total).await;
        read += new.len() as u64;
        progress.at(read, total);
        out.problems.extend(problems);
        if files.is_empty() {
            continue;
        }
        out.files_added += files.len();
        match by_path.get(&f.path) {
            Some(m) => {
                let mut tx = pool.begin().await?;
                insert_files(&mut tx, m.id, &files).await?;
                tx.commit().await?;
            }
            None => {
                let thumb = first_thumbnail(uploads, root, &files).await;
                create(pool, me, &f.name, &files, thumb, Some(f.path.clone())).await?;
                out.models_added += 1;
            }
        }
    }

    // Files that are gone, and the scanned models left with none.
    progress.check()?;
    progress.say("Dropping files that are gone");
    let mut emptied = HashSet::new();
    for k in &known {
        if !on_disk.contains(k.file_name.as_str())
            && model_files::library_path(root, &k.file_name).is_none()
        {
            pool.run(q("DELETE FROM model_files WHERE id = $1").bind(k.id))
                .await?;
            out.files_removed += 1;
            emptied.insert(k.model_id);
        }
    }
    for id in emptied {
        let left: i64 = pool
            .scalar(q("SELECT count(*) FROM model_files WHERE model_id = $1").bind(id))
            .await?;
        let scanned: Option<Option<String>> = pool
            .scalar_opt(q("SELECT library_path FROM models WHERE id = $1").bind(id))
            .await?;
        if left == 0 && matches!(scanned, Some(Some(_))) {
            let names = own_files(pool, &[id]).await?;
            pool.run(q("UPDATE models SET parent_id = NULL WHERE parent_id = $1").bind(id))
                .await?;
            pool.run(q("DELETE FROM models WHERE id = $1").bind(id))
                .await?;
            remove_files(uploads, &names).await;
        }
    }
    Ok(out)
}

/// Hashes the new files of a found model, counting each for the job's
/// progress (`before` of `total` were read already).
async fn read_new(
    root: &Path,
    paths: &[&String],
    progress: &Progress,
    before: u64,
    total: u64,
) -> (Vec<NewFile>, Vec<String>) {
    let root = root.to_path_buf();
    let paths: Vec<String> = paths.iter().map(|p| (*p).clone()).collect();
    let progress = progress.clone();
    tokio::task::spawn_blocking(move || {
        let mut files = Vec::new();
        let mut problems = Vec::new();
        for (i, rel) in paths.into_iter().enumerate() {
            progress.at(before + i as u64, total);
            let Some(format) = model_files::format_of(&rel) else {
                continue;
            };
            match model_files::hash_file(&root.join(&rel)) {
                Ok((size, sha256)) => files.push(NewFile {
                    source: "library",
                    original_name: model_files::base_name(&rel).to_string(),
                    file_name: rel,
                    format,
                    size,
                    sha256,
                }),
                Err(e) => problems.push(format!("{rel}: {e:#}")),
            }
        }
        (files, problems)
    })
    .await
    .unwrap_or_default()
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

/// Fills in what each sliced 3MF takes to print, reading a file the first
/// time it's asked for.
pub async fn with_plates(
    pool: &Db,
    uploads: &Path,
    library: &Path,
    mut d: LibraryModelDetail,
) -> AppResult<LibraryModelDetail> {
    for f in d.files.iter_mut().filter(|f| f.format == "3mf") {
        #[derive(sqlx::FromRow)]
        struct Info {
            file_name: String,
            print_info: Option<String>,
        }
        let Some(info): Option<Info> = pool
            .opt(q("SELECT file_name, print_info FROM model_files WHERE id = $1").bind(f.id))
            .await?
        else {
            continue;
        };
        let plates = match info.print_info.as_deref().map(serde_json::from_str) {
            Some(Ok(p)) => p,
            _ => {
                let Some(path) = file_path(uploads, library, f, &info.file_name) else {
                    continue;
                };
                let plates = tokio::task::spawn_blocking(move || model_files::sliced_plates(&path))
                    .await
                    .unwrap_or_default();
                let json = serde_json::to_string(&plates).map_err(anyhow::Error::from)?;
                pool.run(
                    q("UPDATE model_files SET print_info = $2 WHERE id = $1")
                        .bind(f.id)
                        .bind(json),
                )
                .await?;
                plates
            }
        };
        f.plates = plates;
    }
    Ok(d)
}

/// A file or print name boiled down for matching: `3D_Benchy_plate_1.gcode.3mf`
/// is `3dbenchy`.
fn plain_name(name: &str) -> String {
    let mut n = model_files::base_name(name).to_lowercase();
    loop {
        let before = n.len();
        for ext in [".3mf", ".gcode", ".bgcode", ".stl", ".obj", ".step", ".stp"] {
            if let Some(s) = n.strip_suffix(ext) {
                n = s.to_string();
            }
        }
        if n.len() == before {
            break;
        }
    }
    static PLATE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[\s_-]*plate[\s_-]*\d+$").unwrap());
    let n = PLATE.replace(&n, "");
    n.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Links a new print to the one model of yours whose name, or a file's
/// name, matches the print's. Several matches, or none, leave it alone.
pub async fn link_print(pool: &Db, me: Uuid, print_id: Uuid, name: &str) -> AppResult<()> {
    let wanted = plain_name(name);
    if wanted.len() < 3 {
        return Ok(());
    }
    #[derive(sqlx::FromRow)]
    struct Candidate {
        id: Uuid,
        name: String,
    }
    let names: Vec<Candidate> = pool
        .all(
            q("SELECT m.id, m.name FROM models m WHERE m.owner_id = $1 \
               UNION ALL \
               SELECT f.model_id AS id, f.original_name AS name FROM model_files f \
               JOIN models m ON m.id = f.model_id WHERE m.owner_id = $1")
            .bind(me),
        )
        .await?;
    let mut found: Vec<Uuid> = names
        .into_iter()
        .filter(|c| plain_name(&c.name) == wanted)
        .map(|c| c.id)
        .collect();
    found.sort();
    found.dedup();
    if let [only] = found.as_slice() {
        pool.run(
            q("UPDATE prints SET model_id = $2 WHERE id = $1 AND owner_id = $3 AND model_id IS NULL")
                .bind(print_id)
                .bind(*only)
                .bind(me),
        )
        .await?;
    }
    Ok(())
}

/// Sets which of your models a print of yours was, or none.
pub async fn set_print_model(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    model_id: Option<Uuid>,
) -> AppResult<()> {
    if let Some(m) = model_id {
        row(pool, me, m).await?;
    }
    let n = pool
        .run(
            q("UPDATE prints SET model_id = $2 WHERE id = $1 AND owner_id = $3")
                .bind(print_id)
                .bind(model_id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("print"));
    }
    Ok(())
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
               f.sha256, f.created_at, f.file_name \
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
