//! The model library: your STL, 3MF, OBJ and STEP files, grouped into
//! models with a designer, license, tags and a picture.
//!
//! Uploaded files live in `UPLOAD_DIR/models` as `<uuid>.<format>`; files a
//! scan found stay where they are in the library folder, and only their
//! path is kept.

mod change;
mod files;
mod prints;
mod queries;
mod scan;
mod settings;
mod sizes;

pub use change::{
    add_files, batch, create, delete, free_name, replace_files, update, upload_duplicates,
};
use change::{clean_tag, insert_files, own_files, remove_files};
pub use files::{
    clear_thumbnail, delete_file, duplicates, file, file_path, files_of, first_thumbnail,
    open_link, opened, remove_orphan_files, save_picture, set_thumbnail, thumbnail,
};
pub use prints::{Queued, link_print, queued, set_print_model, with_plates};
use queries::row;
pub use queries::{MAX_PAGE, facets, get, list, page, summary};
pub use scan::{library_folder, scan};
pub use settings::fill as fill_print_settings;
pub use sizes::fill as fill_sizes;

use crate::{
    db::{Db, Dec, q},
    error::AppResult,
    models::LibraryModel,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::{
    collections::HashMap,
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
                thumbnail_url: thumbnail_url(r.id, r.thumbnail.as_deref()),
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

/// The address of a model's thumbnail, which changes with the picture.
pub(crate) fn thumbnail_url(id: Uuid, thumbnail: Option<&str>) -> Option<String> {
    thumbnail.map(|t| {
        let v = t.split('.').next().unwrap_or(t);
        format!("/api/models/{id}/thumbnail?v={v}")
    })
}
