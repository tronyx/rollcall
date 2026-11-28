//! Barcodes each account has confirmed, so scanning the same box again
//! fills in the filament it was saved as.

use crate::{
    db::{Db, Tx, now, q},
    error::AppResult,
    models::Filament,
    repo::filaments,
};
use uuid::Uuid;

/// The filament `me` saved this barcode as, if it's still one they can see.
pub async fn saved(pool: &Db, me: Uuid, code: &str) -> AppResult<Option<Filament>> {
    let id: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT filament_id FROM barcodes WHERE owner_id = $1 AND code = $2")
                .bind(me)
                .bind(code.to_string()),
        )
        .await?;
    let Some(id) = id else { return Ok(None) };
    // A filament in a location that is no longer shared isn't shown.
    Ok(filaments::get_filament(pool, me, id).await.ok())
}

/// Remembers that `code` is `filament`, for `me`.
pub async fn remember(tx: &mut Tx, me: Uuid, code: &str, filament: Uuid) -> AppResult<()> {
    tx.run(
        q("DELETE FROM barcodes WHERE owner_id = $1 AND code = $2")
            .bind(me)
            .bind(code.to_string()),
    )
    .await?;
    tx.run(
        q("INSERT INTO barcodes (owner_id, code, filament_id, updated_at) VALUES ($1, $2, $3, $4)")
            .bind(me)
            .bind(code.to_string())
            .bind(filament)
            .bind(now()),
    )
    .await?;
    Ok(())
}
