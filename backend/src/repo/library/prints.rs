//! Models and prints: what a sliced file takes to print, and which model a
//! print is of.

use super::{file_path, row};
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    model_files,
    models::{LibraryModelDetail, ModelFile, SlicedPlate},
};
use std::{collections::HashMap, path::Path};
use uuid::Uuid;

/// Fills in what each sliced 3MF takes to print, reading a file the first
/// time it's asked for and keeping what it found.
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
        let Some((plates, read)) = plates_of(
            uploads,
            library,
            f,
            &info.file_name,
            info.print_info.as_deref(),
        )
        .await?
        else {
            continue;
        };
        if let Some(json) = read {
            pool.run(
                q("UPDATE model_files SET print_info = $2 WHERE id = $1")
                    .bind(f.id)
                    .bind(json),
            )
            .await?;
        }
        f.plates = plates;
    }
    Ok(d)
}

/// What the plates of a sliced 3MF take: what was read from it before,
/// else read from the file now, with what to keep of it. None when the
/// file can't be found.
async fn plates_of(
    uploads: &Path,
    library: &Path,
    f: &ModelFile,
    file_name: &str,
    print_info: Option<&str>,
) -> AppResult<Option<(Vec<SlicedPlate>, Option<String>)>> {
    if let Some(Ok(plates)) = print_info
        .filter(|j| counts_objects(j))
        .map(serde_json::from_str)
    {
        return Ok(Some((plates, None)));
    }
    let Some(path) = file_path(uploads, library, f, file_name) else {
        return Ok(None);
    };
    let plates = tokio::task::spawn_blocking(move || model_files::sliced_plates(&path))
        .await
        .unwrap_or_default();
    let json = serde_json::to_string(&plates).map_err(anyhow::Error::from)?;
    Ok(Some((plates, Some(json))))
}

/// The models in your print queue: each one's thumbnail and sliced 3MFs
/// with their plates, in the order a model's page lists its files. Two
/// reads for the whole queue. A 3MF never read before is read now, and
/// what it takes is kept after the answer, so the next one needn't.
pub async fn queued(
    pool: &Db,
    uploads: &Path,
    library: &Path,
    me: Uuid,
) -> AppResult<HashMap<Uuid, Queued>> {
    let models: Vec<(Uuid, Option<String>)> = pool
        .all(
            q("SELECT m.id, m.thumbnail FROM models m \
               WHERE m.owner_id = $1 \
                 AND m.id IN (SELECT model_id FROM print_queue WHERE owner_id = $1)")
            .bind(me),
        )
        .await?;
    let mut out: HashMap<Uuid, Queued> = models
        .into_iter()
        .map(|(id, thumbnail)| {
            (
                id,
                Queued {
                    thumbnail_url: super::thumbnail_url(id, thumbnail.as_deref()),
                    files: Vec::new(),
                },
            )
        })
        .collect();
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        file: ModelFile,
        file_name: String,
        print_info: Option<String>,
    }
    let rows: Vec<Row> = pool
        .all(
            q(
                "SELECT f.id, f.model_id, f.source, f.original_name, f.format, f.size_bytes, \
                      f.sha256, f.created_at, f.print_printer, f.print_nozzle_mm, \
                      f.print_layer_mm, f.print_bed_type, f.size_x_mm, f.size_y_mm, f.size_z_mm, \
                      f.file_name, f.print_info \
               FROM model_files f JOIN models m ON m.id = f.model_id \
               WHERE m.owner_id = $1 AND f.format = '3mf' \
                 AND f.model_id IN (SELECT model_id FROM print_queue WHERE owner_id = $1) \
               ORDER BY lower(f.original_name), f.id",
            )
            .bind(me),
        )
        .await?;
    let mut read = Vec::new();
    for r in rows {
        let Some((plates, json)) = plates_of(
            uploads,
            library,
            &r.file,
            &r.file_name,
            r.print_info.as_deref(),
        )
        .await?
        else {
            continue;
        };
        if let Some(json) = json {
            read.push((r.file.id, json));
        }
        if let Some(m) = out.get_mut(&r.file.model_id) {
            m.files.push(ModelFile { plates, ..r.file });
        }
    }
    if !read.is_empty() {
        let pool = pool.clone();
        tokio::spawn(async move {
            for (id, json) in read {
                let kept = pool
                    .run(
                        q("UPDATE model_files SET print_info = $2 WHERE id = $1")
                            .bind(id)
                            .bind(json),
                    )
                    .await;
                if let Err(e) = kept {
                    tracing::warn!("could not keep what a 3MF takes to print: {e}");
                }
            }
        });
    }
    Ok(out)
}

/// A model in the print queue, as `queued` reads it.
pub struct Queued {
    pub thumbnail_url: Option<String>,
    /// Its sliced 3MFs, with their plates.
    pub files: Vec<ModelFile>,
}

/// Whether what was read from a 3MF before says how many objects its
/// sliced plates print: read before Rollcall counted them, it is read again.
fn counts_objects(json: &str) -> bool {
    let Ok(serde_json::Value::Array(plates)) = serde_json::from_str(json) else {
        return false;
    };
    plates
        .iter()
        .all(|p| p["sliced"] == serde_json::Value::Bool(false) || p.get("objects").is_some())
}

/// Fills in a print's count of objects from its model, when it has none:
/// the objects on the plate, less any skipped while it printed, when the
/// model's 3MFs have just one sliced plate between them that says.
/// Otherwise there's no telling which plate it printed. Only a suggestion:
/// the print's pieces are yours to set.
pub async fn fill_objects(pool: &Db, me: Uuid, print_id: Uuid) -> AppResult<()> {
    let row: Option<(Option<Uuid>, i32)> = pool
        .opt(
            q("SELECT model_id, objects_skipped FROM prints \
               WHERE id = $1 AND owner_id = $2 AND objects IS NULL")
            .bind(print_id)
            .bind(me),
        )
        .await?;
    let Some((Some(model), skipped)) = row else {
        return Ok(());
    };
    let infos: Vec<Option<String>> = pool
        .column(
            q("SELECT print_info FROM model_files WHERE model_id = $1 AND print_info IS NOT NULL")
                .bind(model),
        )
        .await?;
    let plates: Vec<SlicedPlate> = infos
        .iter()
        .flatten()
        .filter_map(|j| serde_json::from_str::<Vec<SlicedPlate>>(j).ok())
        .flatten()
        .filter(|p| p.sliced)
        .collect();
    if let [plate] = plates.as_slice()
        && let Some(n) = plate
            .objects
            .map(|n| n - skipped.max(0))
            .filter(|n| (1..=crate::repo::orders::MAX_QUANTITY).contains(n))
    {
        pool.run(
            q("UPDATE prints SET objects = $2 WHERE id = $1 AND objects IS NULL")
                .bind(print_id)
                .bind(n),
        )
        .await?;
    }
    Ok(())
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
        fill_objects(pool, me, print_id).await?;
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
    fill_objects(pool, me, print_id).await
}
