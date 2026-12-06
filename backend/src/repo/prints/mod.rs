mod by_hand;
mod from_printer;
mod queries;
mod slices;
mod slots;

use by_hand::BY_HAND;
pub use by_hand::{log_by_hand, log_several_by_hand};
pub use from_printer::{UsedTray, create_from_printer, create_needing_grams, estimate};
pub use queries::{DEFAULT_PAGE, MAX_PAGE, get, list, page};
pub use slices::{again, create, printed, temp_name};
use slices::{drop_old_slices, insert, same_job, waiting_slice};
use slots::{MAX_SLOTS, Taking, log_slot, undo_slot};
pub use slots::{add_slot, assign, match_spool, remove_slot, undo, undo_event};

use crate::{
    db::{Db, now, q, upsert},
    error::{AppError, AppResult},
    models::SlicerProfile,
};
use uuid::Uuid;

/// Prices a print's electricity as it is logged, at the watts and rate of
/// that moment: see [`super::snapshots`].
async fn price_power(pool: &Db, id: Uuid) -> AppResult<()> {
    super::snapshots::fill_power(pool, super::snapshots::Prints::One(id)).await?;
    Ok(())
}

/// When a print was printed, for putting prints in order and telling
/// recent ones: when it finished, or for a slice still waiting (and a
/// record from a backup made before prints had a finish time) when it was
/// made. For the `prints` table as `p`.
pub(crate) const PRINTED_AT: &str = "coalesce(p.finished_at, p.created_at)";

/// Removes a print, giving back the filament it took.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    get(pool, me, id).await?;
    let slots: Vec<i16> = pool
        .column(
            q("SELECT slot FROM print_slots WHERE print_id = $1 AND status = 'logged'").bind(id),
        )
        .await?;
    for slot in slots {
        undo_slot(pool, me, id, slot, false).await?;
    }
    let n = pool
        .run(q("DELETE FROM prints WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("print"));
    }
    Ok(())
}

/// Records that a slicer preset is this filament (on export from Rollcall).
pub async fn save_profile(pool: &Db, me: Uuid, p: &SlicerProfile) -> AppResult<SlicerProfile> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name must not be empty".into()));
    }
    super::filaments::access(pool, me, p.filament_id).await?;
    let sql = upsert(
        pool.backend(),
        "INSERT INTO slicer_profiles (name, color_hex, filament_id, owner_id, updated_at) \
         VALUES ($1, '', $2, $3, $4)",
        "owner_id, name, color_hex",
        &["filament_id", "updated_at"],
    );
    pool.run(q(sql).bind(name).bind(p.filament_id).bind(me).bind(now()))
        .await?;
    Ok(SlicerProfile {
        name: name.to_string(),
        color_hex: String::new(),
        filament_id: p.filament_id,
    })
}

pub async fn profiles(
    pool: &Db,
    me: Uuid,
    filament_id: Option<Uuid>,
) -> AppResult<Vec<SlicerProfile>> {
    Ok(pool
        .all(
            q(r#"
        SELECT name, color_hex, filament_id FROM slicer_profiles
        WHERE owner_id = $2 AND ($1 IS NULL OR filament_id = $1)
        ORDER BY name, color_hex
        "#)
            .bind(filament_id)
            .bind(me),
        )
        .await?)
}

pub async fn delete_profile(pool: &Db, me: Uuid, name: &str) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM slicer_profiles WHERE name = $1 AND owner_id = $2")
                .bind(name)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("slicer profile"));
    }
    Ok(())
}
