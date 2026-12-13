//! The shelf and the printers: a spool is either in a printer slot, where
//! filament comes off it, or on the shelf (anywhere else, dry boxes
//! included). Putting one in a slot is in `repo::connections`; this puts
//! one back, and tidies entries of several spools left in a printer from
//! before a slot held one spool.

use super::{Take, get_spool, require_edit, split_off};
use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{SpoolStatus, SpoolView},
    repo::lookups,
};
use uuid::Uuid;

/// Takes a spool out of every printer slot it's in and puts it back where
/// it lives: `location` (a dry box, say) when given, else the location it
/// had (loading a spool leaves its location alone, so that's its dry box
/// or wherever it was), else the Shelf. A location that's a printer's or
/// an AMS slot's, kept from before the shelf, isn't a place to go back to.
pub async fn shelve(pool: &Db, me: Uuid, id: Uuid, location: Option<Uuid>) -> AppResult<SpoolView> {
    require_edit(pool, me, id).await?;
    let owner: Uuid = pool
        .scalar(q("SELECT owner_id FROM spools WHERE id = $1").bind(id))
        .await?;
    if let Some(loc) = location
        && lookups::editable_location_owner(pool, me, loc).await? != owner
    {
        return Err(AppError::BadRequest(
            "That location is someone else's: the spool stays with its owner.".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    super::lock(&mut tx, id).await?;
    let home: Option<Uuid> = tx
        .scalar_opt::<Option<Uuid>>(
            q(
                "SELECT l.id FROM spools s JOIN locations l ON l.id = s.location_id \
               WHERE s.id = $1 AND l.owner_id = s.owner_id \
               AND l.kind NOT IN ('printer', 'ams_slot')",
            )
            .bind(id),
        )
        .await?
        .flatten();
    let loc = match location.or(home) {
        Some(loc) => loc,
        None => lookups::shelf_in(&mut tx, owner).await?,
    };
    tx.run(q("DELETE FROM printer_slots WHERE spool_id = $1").bind(id))
        .await?;
    tx.run(
        q("UPDATE spools SET location_id = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(loc)
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    get_spool(pool, me, id).await
}

/// Puts what was left in printers before a slot held one spool right, once
/// at start-up (it changes nothing after that):
/// - an entry of several spools in printer slots gives each slot a spool
///   of its own, taken out of the entry;
/// - an entry of several still at a printer's location keeps one spool
///   there, and the rest go to the shelf.
pub async fn tidy(pool: &Db) -> AppResult<usize> {
    let mut changed = 0;
    let slotted: Vec<(Uuid, i16, Uuid)> = pool
        .all(q(
            "SELECT ps.printer_id, ps.slot, ps.spool_id FROM printer_slots ps \
             JOIN spools s ON s.id = ps.spool_id WHERE s.spool_count > 1 \
             ORDER BY ps.spool_id, ps.printer_id, ps.slot",
        ))
        .await?;
    let mut first: Option<Uuid> = None;
    for (printer_id, slot, spool_id) in slotted {
        let mut tx = pool.begin().await?;
        // The first slot takes the spool in use; any more take sealed ones.
        let take = if first == Some(spool_id) {
            Take::Unopened
        } else {
            Take::InUse
        };
        first = Some(spool_id);
        if let Some(new) = split_off(&mut tx, spool_id, take, Some(SpoolStatus::Active)).await? {
            tx.run(
                q("UPDATE printer_slots SET spool_id = $3 WHERE printer_id = $1 AND slot = $2")
                    .bind(printer_id)
                    .bind(slot)
                    .bind(new),
            )
            .await?;
            changed += 1;
        }
        tx.commit().await?;
    }
    let at_printers: Vec<(Uuid, Uuid)> = pool
        .all(q(
            "SELECT s.id, s.owner_id FROM spools s JOIN locations l ON l.id = s.location_id \
             WHERE s.spool_count > 1 AND l.kind IN ('printer', 'ams_slot') \
             AND s.status <> 'empty' \
             AND NOT EXISTS (SELECT 1 FROM printer_slots ps WHERE ps.spool_id = s.id)",
        ))
        .await?;
    for (id, owner) in at_printers {
        let mut tx = pool.begin().await?;
        // The one taken out stays at the printer; the entry goes on the shelf.
        if split_off(&mut tx, id, Take::InUse, None).await?.is_some() {
            let shelf = lookups::shelf_in(&mut tx, owner).await?;
            tx.run(
                q("UPDATE spools SET location_id = $2 WHERE id = $1")
                    .bind(id)
                    .bind(shelf),
            )
            .await?;
            changed += 1;
        }
        tx.commit().await?;
    }
    Ok(changed)
}
