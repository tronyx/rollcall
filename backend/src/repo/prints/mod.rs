mod by_hand;
mod from_printer;
mod queries;
mod slices;
mod slots;
mod split;

use by_hand::BY_HAND;
pub use by_hand::{log_by_hand, log_several_by_hand};
pub use from_printer::{
    RanOut, RanOuts, UsedTray, create_from_printer, create_needing_grams, estimate, next_run,
    reprint_of, runs, same_name_runs,
};
pub use queries::{DEFAULT_PAGE, MAX_PAGE, get, list, page};
pub use slices::{again, create, create_late, mark_printing, printed, slicer_has, temp_name};
use slices::{drop_old_slices, insert, same_job, waiting_slice};
use slots::{MAX_SLOTS, Taking, log_slot, undo_slot};
pub use slots::{add_slot, assign, match_spool, not_ran_out, remove_slot, undo, undo_event};
pub use split::{split, unsplit};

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
/// made. For the `prints` table as `p`. The database works the column out
/// as `coalesce(finished_at, created_at)`, and indexes it with the owner.
pub(crate) const PRINTED_AT: &str = "p.printed_at";

/// Removes a print, giving back the filament it took, and what was left on
/// a spool that ran out during it.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    get(pool, me, id).await?;
    split::undo_all_emptied(pool, me, id).await?;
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

/// Records that a slicer preset is this filament, in its color or in any (on
/// export from Rollcall).
pub async fn save_profile(pool: &Db, me: Uuid, p: &SlicerProfile) -> AppResult<SlicerProfile> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name must not be empty".into()));
    }
    let color = match p.color_hex.trim() {
        "" => String::new(),
        c => crate::gcode::hex_color(c)
            .ok_or_else(|| AppError::BadRequest("color_hex must be a color as #RRGGBB".into()))?,
    };
    super::filaments::access(pool, me, p.filament_id).await?;
    let sql = upsert(
        pool.backend(),
        "INSERT INTO slicer_profiles (name, color_hex, filament_id, owner_id, updated_at) \
         VALUES ($1, $2, $3, $4, $5)",
        "owner_id, name, color_hex",
        &["filament_id", "updated_at"],
    );
    pool.run(
        q(sql)
            .bind(name)
            .bind(color.as_str())
            .bind(p.filament_id)
            .bind(me)
            .bind(now()),
    )
    .await?;
    Ok(SlicerProfile {
        name: name.to_string(),
        color_hex: color,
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

/// How far apart two colors can be and still count as the same: a slicer's
/// "Bambu Green" and the catalog's differ by a few steps at most, while
/// neighbouring colors in a range (Bambu Green, Mistletoe Green) are further.
const SAME_COLOR: i32 = 40;

/// Whether two `#RRGGBB` colors are the same, give or take [`SAME_COLOR`].
pub(crate) fn same_color(a: &str, b: &str) -> bool {
    let rgb = |c: &str| -> Option<[i32; 3]> {
        let h = crate::gcode::hex_color(c)?;
        let v = |i: usize| i32::from_str_radix(&h[i..i + 2], 16).ok();
        Some([v(1)?, v(3)?, v(5)?])
    };
    match (rgb(a), rgb(b)) {
        (Some(a), Some(b)) => {
            let d: i32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
            d <= SAME_COLOR * SAME_COLOR
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn same_color() {
        use super::same_color;
        assert!(same_color("#00AE42", "#00ae42"));
        assert!(same_color("#00AE42", "#05B048FF"));
        // Bambu Green and Mistletoe Green, black and charcoal: different.
        assert!(!same_color("#00AE42", "#3F8E43"));
        assert!(!same_color("#000000", "#3E3E3E"));
        assert!(!same_color("#000000", ""));
    }
}
