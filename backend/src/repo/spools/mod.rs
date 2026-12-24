mod change;
mod check;
mod groups;
mod listing;
mod shelf;
mod weight;

pub(crate) use change::{
    after_update, check_update, create_spool_in, label_codes, update_spool_in,
};
pub use change::{
    as_update, create_spool, delete_spool, move_spool, set_favorite, unlink_printer_tag,
    update_spool,
};
pub use check::{CheckSpool, check_spool};
use groups::check_spool_count;
pub(crate) use groups::split_off;
pub use groups::{
    Take, duplicates, merge_spools, per_spool, split_spool, split_weights, spools_left,
    unopened_weight,
};
pub(super) use listing::{ListKey, SPOOL_FROM_ORDERED, dry_by, spool_where, yours_first};
pub(in crate::repo) use listing::{ROLLS_IN_SLOTS, at_its_location};
pub use listing::{get_spool, get_spools, list_spools};
pub use shelf::{shelve, tidy};
use weight::CurrentWeight;
pub use weight::{WeightChange, adjust_weight, compute_new_weight, weight_history};
pub(crate) use weight::{adjust_weight_in, lock, log_event, weight_event};

use super::spool_access;
use crate::{
    db::{Db, Tx, q},
    error::{AppError, AppResult},
    models::Access,
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Weigh-ins may read a little over the label weight; matches the DB check.
const MAX_OVERFILL: Decimal = Decimal::from_parts(110, 0, 0, false, 2); // 1.10

/// What you may do with a spool, and who owns it. Not found if you can't see it.
pub async fn access(pool: &Db, me: Uuid, id: Uuid) -> AppResult<(Access, Uuid)> {
    let (access, owner): (Option<String>, Uuid) = pool
        .opt(
            q(format!(
                "SELECT {} AS access, s.owner_id FROM spools s \
                 WHERE s.id = $1 AND s.owner_id IS NOT NULL",
                spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(id)
            .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    let access = Access::parse(access.as_deref()).ok_or(AppError::NotFound("spool"))?;
    Ok((access, owner))
}

/// [`require_edit`] inside a transaction, as the row is when it's locked.
/// The share it rests on is locked too, so an unshare waits for this
/// transaction rather than slipping in before it commits.
pub(crate) async fn require_edit_in(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<Uuid> {
    tx.column::<Uuid>(
        q(format!(
            "SELECT ls.user_id FROM location_shares ls WHERE ls.user_id = $2 \
             AND ls.location_id = (SELECT s.location_id FROM spools s WHERE s.id = $1){}",
            crate::db::for_update(tx.backend())
        ))
        .bind(id)
        .bind(me),
    )
    .await?;
    let (access, owner): (Option<String>, Uuid) = tx
        .opt(
            q(format!(
                "SELECT {} AS access, s.owner_id FROM spools s \
                 WHERE s.id = $1 AND s.owner_id IS NOT NULL",
                spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(id)
            .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    let access = Access::parse(access.as_deref()).ok_or(AppError::NotFound("spool"))?;
    if !access.can_edit() {
        return Err(AppError::Forbidden(
            "This spool is shared with you to view only.".into(),
        ));
    }
    Ok(owner)
}

/// The spool's owner, if you may change the spool.
pub async fn require_edit(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Uuid> {
    let (access, owner) = access(pool, me, id).await?;
    if !access.can_edit() {
        return Err(AppError::Forbidden(
            "This spool is shared with you to view only.".into(),
        ));
    }
    Ok(owner)
}
