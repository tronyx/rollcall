//! Reading models: the filter, a page or a list, one model with its files,
//! and the tags, designers and licenses in use.

use super::{MODEL_COLUMNS, ModelRow, clean_tag, finish, id_marks};
use crate::repo::{contains_pattern, page::Page};
use crate::{
    db::{Db, Dec, ilike, q},
    error::{AppError, AppResult},
    models::{
        FacetCount, LibraryModel, LibraryModelDetail, ModelFacets, ModelFile, ModelFilter, trim_opt,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::HashMap;
use uuid::Uuid;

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
    let pattern =
        f.q.as_deref()
            .and_then(|t| contains_pattern(pool.backend(), t));
    let tag = f.tag.as_deref().and_then(clean_tag);
    // Lowered by the database on both sides, so the two agree on letters
    // past A to Z (SQLite's lower() leaves "É" as it is).
    let designer = trim_opt(f.designer.clone());
    let license = trim_opt(f.license.clone());
    let format = trim_opt(f.format.clone()).map(|d| d.to_lowercase());
    let printer = trim_opt(f.printer.clone());
    let nozzle = trim_opt(f.nozzle.clone());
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
          AND ($4 IS NULL OR lower(m.designer) = lower($4))
          AND ($5 IS NULL OR lower(m.license) = lower($5))
          AND ($6 IS NULL OR EXISTS (SELECT 1 FROM model_files mf
                                     WHERE mf.model_id = m.id AND mf.format = $6))
          AND ($7 IS NULL OR m.parent_id = $7)
          AND ($8 IS NULL OR EXISTS (SELECT 1 FROM model_files mf
                                     WHERE mf.model_id = m.id AND lower(mf.print_printer) = lower($8)))
          AND ($9 IS NULL OR EXISTS (SELECT 1 FROM model_files mf
                                     WHERE mf.model_id = m.id AND mf.print_nozzle_mm = $9))
        "#,
        name_like = ilike(pool.backend(), "m.name", "$2"),
        designer_like = ilike(pool.backend(), "coalesce(m.designer, '')", "$2"),
        notes_like = ilike(pool.backend(), "coalesce(m.notes, '')", "$2"),
        tag_like = ilike(pool.backend(), "t.tag", "$2"),
        file_like = ilike(pool.backend(), "mf.original_name", "$2"),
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
                .bind(f.parent_id)
                .bind(printer)
                .bind(nozzle),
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
    let limit = crate::repo::page::size(limit, MAX_PAGE, MAX_PAGE) as usize;
    let ids = matching(pool, me, f).await?;
    let start = crate::repo::page::start_after(cursor, ids.iter().copied())?;
    let end = (start + limit).min(ids.len());
    let items = by_ids(pool, me, &ids[start..end]).await?;
    let next_cursor = match ids[start..end].last() {
        Some(last) if end < ids.len() => Some(crate::repo::page::after_id(*last, end)),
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

pub(super) async fn row(pool: &Db, me: Uuid, id: Uuid) -> AppResult<ModelRow> {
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
            q("SELECT id, model_id, source, original_name, format, size_bytes, sha256, created_at, \
               print_printer, print_nozzle_mm, print_layer_mm, print_bed_type, \
               size_x_mm, size_y_mm, size_z_mm \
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
    // How many models have a 3MF set up for each printer or nozzle.
    let file_column = |c: &str| {
        q(format!(
            "SELECT min(f.{c}) AS name, count(DISTINCT f.model_id) AS count \
             FROM model_files f JOIN models m ON m.id = f.model_id \
             WHERE m.owner_id = $1 AND f.{c} IS NOT NULL GROUP BY lower(f.{c}) \
             ORDER BY count(DISTINCT f.model_id) DESC, lower(f.{c})"
        ))
        .bind(me)
    };
    Ok(ModelFacets {
        tags,
        designers: pool.all(column("designer")).await?,
        licenses: pool.all(column("license")).await?,
        printers: pool.all(file_column("print_printer")).await?,
        nozzles: pool.all(file_column("print_nozzle_mm")).await?,
    })
}
