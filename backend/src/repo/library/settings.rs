//! What each 3MF was set up to print on (printer, nozzle, layer height and
//! bed), read once from the file and kept on its row for the Models page's
//! filters.

use super::dir;
use crate::{
    connect::threemf,
    db::{Db, q},
    error::AppResult,
    model_files,
};
use std::path::Path;
use uuid::Uuid;

/// Reads the 3MFs not read yet: of one model, or (with None) of everyone.
/// A file that can't be read is marked read with nothing found, so it isn't
/// tried again on every visit.
pub async fn fill(
    pool: &Db,
    uploads: &Path,
    library: &Path,
    model: Option<Uuid>,
) -> AppResult<usize> {
    #[derive(sqlx::FromRow)]
    struct Unread {
        id: Uuid,
        source: String,
        file_name: String,
    }
    let unread: Vec<Unread> = pool
        .all(
            q("SELECT id, source, file_name FROM model_files \
               WHERE format = '3mf' AND print_settings_read = $1 \
               AND ($2 IS NULL OR model_id = $2)")
            .bind(false)
            .bind(model),
        )
        .await?;
    let mut read = 0;
    for f in unread {
        let path = if f.source == "library" {
            model_files::library_path(library, &f.file_name)
        } else {
            Some(dir(uploads).join(&f.file_name))
        };
        let found = match path {
            Some(path) => tokio::task::spawn_blocking(move || {
                std::fs::File::open(path)
                    .ok()
                    .and_then(|f| threemf::Archive::open(std::io::BufReader::new(f)))
                    .map(|mut z| z.print_settings())
                    .unwrap_or_default()
            })
            .await
            .unwrap_or_default(),
            None => threemf::PrintSettings::default(),
        };
        pool.run(
            q(
                "UPDATE model_files SET print_printer = $2, print_nozzle_mm = $3, \
               print_layer_mm = $4, print_bed_type = $5, print_settings_read = $6 \
               WHERE id = $1",
            )
            .bind(f.id)
            .bind(found.printer)
            .bind(found.nozzle_mm)
            .bind(found.layer_mm)
            .bind(found.bed_type)
            .bind(true),
        )
        .await?;
        read += 1;
    }
    Ok(read)
}
