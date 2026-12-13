//! How big each model file is, read once from the file and kept on its row.

use super::dir;
use crate::{
    db::{Db, q},
    error::AppResult,
    model_files, model_size,
};
use rust_decimal::Decimal;
use std::path::Path;
use uuid::Uuid;

/// Measures the model files not measured yet: of one model, or (with None)
/// of everyone. A file that can't be measured is marked read with no size,
/// so it isn't tried again on every visit.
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
        format: String,
    }
    let unread: Vec<Unread> = pool
        .all(
            q("SELECT id, source, file_name, format FROM model_files \
               WHERE size_read = $1 AND ($2 IS NULL OR model_id = $2)")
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
        let format = f.format.clone();
        let size = match path {
            Some(path) => tokio::task::spawn_blocking(move || model_size::size_of(&path, &format))
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let mm = |i: usize| {
            size.and_then(|s| Decimal::from_f64_retain(s[i]))
                .map(|d| d.round_dp(1))
        };
        pool.run(
            q(
                "UPDATE model_files SET size_x_mm = $2, size_y_mm = $3, size_z_mm = $4, \
               size_read = $5 WHERE id = $1",
            )
            .bind(f.id)
            .bind(mm(0))
            .bind(mm(1))
            .bind(mm(2))
            .bind(true),
        )
        .await?;
        read += 1;
    }
    Ok(read)
}
