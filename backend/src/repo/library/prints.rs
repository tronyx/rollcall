//! Models and prints: what a sliced file takes to print, and which model a
//! print is of.

use super::{file_path, row};
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    model_files,
    models::LibraryModelDetail,
};
use std::path::Path;
use uuid::Uuid;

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
