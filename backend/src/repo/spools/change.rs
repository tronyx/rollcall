//! Adding, moving, editing and deleting spools.

use super::{
    CurrentWeight, MAX_OVERFILL, Take, access, check_spool_count, get_spool, lock, log_event,
    per_spool, require_edit, split_off,
};
use crate::repo::{barcodes, drying, filaments, lookups};
use crate::{
    db::{Db, Dec, OptDec, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        Access, CreateSpool, MoveSpool, MovedSpools, Occupants, SpoolStatus, SpoolView,
        UpdateSpool, WeightEventKind, trim_opt,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

/// A filament must belong to the spool's owner.
async fn check_filament_owner(pool: &Db, filament_id: Uuid, owner: Uuid) -> AppResult<()> {
    let ok: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM filaments WHERE id = $1 AND owner_id = $2)")
                .bind(filament_id)
                .bind(owner),
        )
        .await?;
    if !ok {
        return Err(AppError::NotFound("filament"));
    }
    Ok(())
}

/// The label codes on an account's spools, in lower case (they are unique
/// whatever their case).
pub(crate) async fn label_codes(pool: &Db, owner: Uuid) -> AppResult<Vec<String>> {
    let codes: Vec<String> = pool
        .column(
            q("SELECT label_code FROM spools WHERE owner_id = $1 AND label_code IS NOT NULL")
                .bind(owner),
        )
        .await?;
    Ok(codes.iter().map(|c| c.to_lowercase()).collect())
}

/// What a new spool must have whatever else is checked.
fn check_new_spool(input: &CreateSpool) -> AppResult<()> {
    if input.initial_weight_g <= Decimal::ZERO {
        return Err(AppError::BadRequest(
            "initial_weight_g must be positive".into(),
        ));
    }
    check_spool_count(input.spool_count)
}

/// A spool in a location shared with you to edit belongs to the location's
/// owner; any other new spool is yours.
pub async fn create_spool(pool: &Db, me: Uuid, mut input: CreateSpool) -> AppResult<SpoolView> {
    check_new_spool(&input)?;
    let codes = std::mem::take(&mut input.barcodes);
    let owner = match input.location_id {
        Some(loc) => lookups::editable_location_owner(pool, me, loc).await?,
        None => me,
    };
    if let Some(id) = input.filament_id {
        check_filament_owner(pool, id, owner).await?;
    }

    let mut tx = pool.begin().await?;
    let (spool_id, filament_id) = create_spool_in(&mut tx, owner, input).await?;
    // Your barcode links are yours: none for a spool saved for another owner.
    if owner == me && !codes.is_empty() {
        barcodes::link_new_in(&mut tx, me, filament_id, &codes).await?;
    }
    tx.commit().await?;
    get_spool(pool, me, spool_id).await
}

/// Adds a spool for `owner` inside the caller's transaction, so several can
/// be added together or not at all, and returns its id and its filament's.
/// The caller has
/// checked that the account may add to the spool's location for that
/// owner, and that a `filament_id` given is the owner's.
pub(crate) async fn create_spool_in(
    tx: &mut Tx,
    owner: Uuid,
    input: CreateSpool,
) -> AppResult<(Uuid, Uuid)> {
    check_new_spool(&input)?;
    let status = input.status;
    let remaining = input.remaining_weight_g.unwrap_or(input.initial_weight_g);
    let currency = input
        .currency
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty());

    let filament_id = match (input.filament_id, input.filament) {
        (Some(id), None) => id,
        (None, Some(new)) => filaments::find_or_create(tx, owner, new).await?,
        _ => {
            return Err(AppError::BadRequest(
                "provide exactly one of filament_id or filament".into(),
            ));
        }
    };

    let spool_id = new_id();
    tx.run(
        q(r#"
        INSERT INTO spools (
            filament_id, label_code, location_id, status, initial_weight_g, remaining_weight_g,
            tare_weight_g, purchase_price, currency, purchase_date, vendor, lot_number, notes,
            acquisition, discounted, discount_note, opened_at, emptied_at, owner_id,
            id, created_at, updated_at, is_refill, spool_count
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8,
            coalesce($9, (SELECT default_currency FROM user_settings WHERE user_id = $17)),
            $10, $11, $12, $13, $14, $15, CASE WHEN $15 THEN $16 END,
            CASE WHEN $4 IN ('active', 'drying') THEN $19 END,
            CASE WHEN $4 = 'empty' THEN $19 END,
            $17, $18, $19, $19, $20, $21
        )
        "#)
        .bind(filament_id)
        .bind(trim_opt(input.label_code))
        .bind(input.location_id)
        .bind(input.status)
        .bind(input.initial_weight_g)
        .bind(remaining)
        .bind(input.tare_weight_g)
        .bind(input.purchase_price)
        .bind(currency)
        .bind(input.purchase_date)
        .bind(trim_opt(input.vendor))
        .bind(trim_opt(input.lot_number))
        .bind(trim_opt(input.notes))
        .bind(input.acquisition)
        .bind(input.discounted)
        .bind(trim_opt(input.discount_note))
        .bind(owner)
        .bind(spool_id)
        .bind(now())
        .bind(input.is_refill)
        .bind(input.spool_count as i32),
    )
    .await?;

    tx.run(
        q(r#"
        INSERT INTO spool_weight_events (spool_id, kind, delta_g, weight_after_g, created_at)
        VALUES ($1, 'initial', $2, $2, $3)
        "#)
        .bind(spool_id)
        .bind(remaining)
        .bind(now()),
    )
    .await?;
    // A spool added as drying is in a drying session from the start.
    if status == SpoolStatus::Drying {
        drying::start_by_status(tx, spool_id, now()).await?;
    }
    Ok((spool_id, filament_id))
}

/// Whether the account may put a spool of `owner`'s in a location, or in
/// none: someone with edit access can move a spool only between the
/// owner's locations that are shared with them to edit.
async fn check_place(pool: &Db, me: Uuid, owner: Uuid, location: Option<Uuid>) -> AppResult<()> {
    match location {
        Some(loc) => {
            if lookups::editable_location_owner(pool, me, loc).await? != owner {
                return Err(AppError::BadRequest(
                    "A spool can only move between its owner's locations.".into(),
                ));
            }
        }
        None if owner != me => {
            return Err(AppError::BadRequest(
                "Only the owner can take a spool out of a shared location.".into(),
            ));
        }
        None => {}
    }
    Ok(())
}

/// Moves a spool into a location and, with `occupants` set, moves the
/// spools already there out of its way in the same transaction: to where
/// it came from (a swap) or to another location. Either every spool moves
/// or none does. Spools that are used up or archived aren't in the way and
/// stay. Returns the spool and the ones that moved out, as they are now,
/// with each one as it was before (for the activity feed).
pub async fn move_spool(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: MoveSpool,
) -> AppResult<(MovedSpools, Vec<SpoolView>)> {
    let owner = require_edit(pool, me, id).await?;
    check_place(pool, me, owner, input.location_id).await?;
    let before = get_spool(pool, me, id).await?;
    let came_from = before.location_id;

    // Who is in the way, and where they go.
    let mut out: Vec<SpoolView> = Vec::new();
    let mut out_to = None;
    if let (Some(to), true) = (
        input.location_id,
        input.occupants != Occupants::Leave && input.location_id != came_from,
    ) {
        out_to = match input.occupants {
            Occupants::Swap => came_from,
            _ => input.occupants_to,
        };
        if out_to == Some(to) {
            return Err(AppError::BadRequest(
                "Pick another location for the spool that's there now.".into(),
            ));
        }
        // A spool loaded in a printer isn't in the way: only its rolls still
        // at the place count, as its location filter and count have it.
        let in_the_way = format!(
            r#"
            SELECT s.id FROM spools s
            WHERE s.location_id = $1 AND s.id <> $2 AND s.status NOT IN ('empty', 'archived')
              AND {}
            ORDER BY s.id
            "#,
            super::at_its_location()
        );
        let ids: Vec<(Uuid,)> = pool.all(q(in_the_way).bind(to).bind(id)).await?;
        for (other,) in ids {
            let other_owner = require_edit(pool, me, other).await?;
            check_place(pool, me, other_owner, out_to).await?;
            out.push(get_spool(pool, me, other).await?);
        }
    }

    let mut tx = pool.begin().await?;
    // Every row in one order, so two swaps of the same spools can't wait on
    // each other.
    let mut all: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
        out.iter().map(|s| (s.id, s.location_id, out_to)).collect();
    all.push((id, came_from, input.location_id));
    all.sort_by_key(|m| m.0);
    let at = now();
    for (spool, from, to) in all {
        // Only from where it was read: a spool someone moved in the meantime
        // is left where they put it, and the whole move is called off.
        let n = tx
            .run(
                q(r#"
                UPDATE spools SET location_id = $2, updated_at = $3
                WHERE id = $1 AND coalesce(location_id, $1) = coalesce($4, $1)
                "#)
                .bind(spool)
                .bind(to)
                .bind(at)
                .bind(from),
            )
            .await?;
        if n == 0 {
            return Err(AppError::Conflict(
                "A spool was just moved from somewhere else; reload and try again.".into(),
            ));
        }
    }
    tx.commit().await?;

    let mut befores = vec![before];
    let mut moved_out = Vec::with_capacity(out.len());
    for s in out {
        moved_out.push(get_spool(pool, me, s.id).await?);
        befores.push(s);
    }
    Ok((
        MovedSpools {
            spool: get_spool(pool, me, id).await?,
            moved_out,
        },
        befores,
    ))
}

/// Someone with edit access can move a spool only between the owner's
/// locations that are shared with them to edit.
pub async fn update_spool(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: UpdateSpool,
) -> AppResult<SpoolView> {
    check_update(pool, me, id, &input).await?;
    let mut tx = pool.begin().await?;
    let changed = update_spool_in(&mut tx, id, input).await?;
    // Set to Drying here rather than through a drying session: it starts
    // one, in no dryer, as long and as hot as the filament says.
    drying::start_by_status(&mut tx, changed.0, now()).await?;
    tx.commit().await?;
    after_update(pool, me, changed).await
}

/// What [`update_spool`] checks before it changes anything.
pub(crate) async fn check_update(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &UpdateSpool,
) -> AppResult<()> {
    let owner = require_edit(pool, me, id).await?;
    check_filament_owner(pool, input.filament_id, owner).await?;
    check_place(pool, me, owner, input.location_id).await?;
    check_spool_count(input.spool_count)
}

/// [`update_spool`]'s changes inside the caller's transaction, after
/// [`check_update`]. Returns the id of the entry that got them, and
/// whether it has a price. A spool set to Drying gets no drying session
/// here: [`update_spool`] starts one, and a drying run starts its own.
pub(crate) async fn update_spool_in(
    tx: &mut Tx,
    id: Uuid,
    mut input: UpdateSpool,
) -> AppResult<(Uuid, bool)> {
    let mut target = id;
    // Opening (or drying) a spool of a sealed entry of several takes that
    // spool out into its own entry, which gets the changes; the rest stay
    // sealed where they were. The view returned is the new entry's. Taking
    // it out and changing it are one transaction: if the changes are
    // refused, the entry is left whole.
    if matches!(input.status, SpoolStatus::Active | SpoolStatus::Drying) {
        lock(tx, id).await?;
        let cur: (SpoolStatus, i32) = tx
            .one(q("SELECT status, spool_count FROM spools WHERE id = $1").bind(id))
            .await?;
        if cur.0 == SpoolStatus::Sealed
            && cur.1 > 1
            && input.spool_count == cur.1 as u32
            && let Some(new) = split_off(tx, id, Take::Unopened, None).await?
        {
            let made: (Dec, OptDec) = tx
                .one(
                    q("SELECT initial_weight_g, purchase_price FROM spools WHERE id = $1")
                        .bind(new),
                )
                .await?;
            input.spool_count = 1;
            input.initial_weight_g = made.0.0;
            input.purchase_price = made.1.0;
            input.label_code = None;
            target = new;
        }
    }
    let priced = input.purchase_price.is_some();
    apply_update(tx, target, input).await?;
    Ok((target, priced))
}

/// The spool after [`update_spool_in`] is committed.
pub(crate) async fn after_update(
    pool: &Db,
    me: Uuid,
    (id, priced): (Uuid, bool),
) -> AppResult<SpoolView> {
    if priced {
        // Prints logged while the spool had no price get their cost now
        // that it has one. Ones that have a cost keep it, whatever the
        // price is changed to.
        crate::repo::snapshots::fill_slots(pool, Some(id)).await?;
    }
    get_spool(pool, me, id).await
}

/// Writes an update inside the caller's transaction. The caller has checked
/// that the account may make it.
async fn apply_update(tx: &mut Tx, id: Uuid, input: UpdateSpool) -> AppResult<()> {
    let at = now();
    // Writing the row first locks it until the transaction ends.
    let n = tx
        .run(
            q("UPDATE spools SET updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(at),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    let cur: CurrentWeight = tx
        .one(
            q(r#"
        SELECT remaining_weight_g, initial_weight_g, tare_weight_g, status, spool_count
        FROM spools WHERE id = $1
        "#)
            .bind(id),
        )
        .await?;
    // More or fewer spools add or take off whole spools of filament. What's
    // left can't stay above what the entry now holds (with the 10% the
    // database allows for overfill), so a smaller entry is cut down to full.
    let mut target = cur.remaining_weight_g;
    let mut notes = Vec::new();
    if input.spool_count != cur.spool_count {
        let change = per_spool(input.initial_weight_g, input.spool_count)
            * (Decimal::from(input.spool_count) - Decimal::from(cur.spool_count));
        target = (target + change).max(Decimal::ZERO);
        notes.push(format!(
            "Spools: {} → {}",
            cur.spool_count, input.spool_count
        ));
    }
    if target > input.initial_weight_g * MAX_OVERFILL {
        target = input.initial_weight_g;
        notes.push("cut down to the new net weight".into());
    }
    // Marking a spool empty means nothing is left on it: whatever the
    // weight still said goes, logged as a correction like any other.
    if input.status == SpoolStatus::Empty && cur.status != SpoolStatus::Empty && !target.is_zero() {
        target = Decimal::ZERO;
        notes.push("marked empty".into());
    }
    let delta = target - cur.remaining_weight_g;
    // Whole spools coming or going don't open a sealed one.
    let status = match input.status {
        _ if delta.is_zero() => input.status,
        _ if target.is_zero() => SpoolStatus::Empty,
        SpoolStatus::Empty => SpoolStatus::Active,
        other => other,
    };
    // Coming out of the dryer is when it was last dried, unless the update
    // says when itself, or the time was already set while it was drying.
    let mut last_dried_at = input.last_dried_at;
    if cur.status == SpoolStatus::Drying && status != SpoolStatus::Drying {
        let (stored,): (Option<DateTime<Utc>>,) = tx
            .one(q("SELECT last_dried_at FROM spools WHERE id = $1").bind(id))
            .await?;
        let began = crate::repo::activity::status_since(tx, id, SpoolStatus::Drying).await?;
        if stamp_dried(stored, input.last_dried_at, began) {
            last_dried_at = Some(at);
        }
    }
    tx.run(
        q(r#"
        UPDATE spools SET
            filament_id      = $2,
            label_code       = $3,
            location_id      = $4,
            status           = $5,
            initial_weight_g = $6,
            tare_weight_g    = $7,
            purchase_price   = $8,
            currency         = upper($9),
            purchase_date    = $10,
            vendor           = $11,
            lot_number       = $12,
            last_dried_at    = $13,
            notes            = $14,
            acquisition      = $15,
            discounted       = $16,
            discount_note    = CASE WHEN $16 THEN $17 END,
            opened_at  = CASE WHEN $5 IN ('active', 'drying', 'empty')
                              THEN coalesce(opened_at, $18) ELSE opened_at END,
            emptied_at = CASE WHEN $5 = 'empty' THEN coalesce(emptied_at, $18) END,
            updated_at = $18,
            is_refill  = $19,
            spool_count = $20,
            remaining_weight_g = $21
        WHERE id = $1
        "#)
        .bind(id)
        .bind(input.filament_id)
        .bind(trim_opt(input.label_code))
        .bind(input.location_id)
        .bind(status)
        .bind(input.initial_weight_g)
        .bind(input.tare_weight_g)
        .bind(input.purchase_price)
        .bind(input.currency.trim())
        .bind(input.purchase_date)
        .bind(trim_opt(input.vendor))
        .bind(trim_opt(input.lot_number))
        .bind(last_dried_at)
        .bind(trim_opt(input.notes))
        .bind(input.acquisition)
        .bind(input.discounted)
        .bind(trim_opt(input.discount_note))
        .bind(at)
        .bind(input.is_refill)
        .bind(input.spool_count as i32)
        .bind(target),
    )
    .await?;

    if cur.status == SpoolStatus::Drying && status != SpoolStatus::Drying {
        drying::end_left(tx, id, at).await?;
    }
    if !delta.is_zero() {
        let mut note = notes.join(", ");
        if let Some(first) = note.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        log_event(
            tx,
            id,
            WeightEventKind::Correction,
            delta,
            target,
            None,
            None,
            Some(note),
        )
        .await?;
    }
    Ok(())
}

/// Whether a spool leaving the dryer gets "last dried" set to now. Not when
/// the update gives another time than the one `stored` (compared to the
/// minute, which is all the edit form sends), and not when the stored time
/// was set after the drying `began`, as far as the activity feed knows.
fn stamp_dried(
    stored: Option<DateTime<Utc>>,
    sent: Option<DateTime<Utc>>,
    began: Option<DateTime<Utc>>,
) -> bool {
    let minute = |t: Option<DateTime<Utc>>| t.map(|t| t.timestamp().div_euclid(60));
    if minute(sent) != minute(stored) {
        return false;
    }
    !matches!((stored, began), (Some(dried), Some(began)) if dried > began)
}

/// Stars a spool, or takes its star off.
pub async fn set_favorite(pool: &Db, me: Uuid, id: Uuid, favorite: bool) -> AppResult<SpoolView> {
    require_edit(pool, me, id).await?;
    pool.run(
        q("UPDATE spools SET favorite = $2 WHERE id = $1")
            .bind(id)
            .bind(favorite),
    )
    .await?;
    get_spool(pool, me, id).await
}

/// The spool as it is, as an update, to change one thing about it.
pub fn as_update(s: &SpoolView) -> UpdateSpool {
    UpdateSpool {
        filament_id: s.filament_id,
        label_code: s.label_code.clone(),
        location_id: s.location_id,
        status: s.status,
        initial_weight_g: s.initial_weight_g,
        tare_weight_g: s.tare_weight_g,
        is_refill: s.is_refill,
        spool_count: s.spool_count,
        purchase_price: s.purchase_price,
        currency: s.currency.clone(),
        purchase_date: s.purchase_date,
        vendor: s.vendor.clone(),
        acquisition: s.acquisition,
        discounted: s.discounted,
        discount_note: s.discount_note.clone(),
        lot_number: s.lot_number.clone(),
        last_dried_at: s.last_dried_at,
        notes: s.notes.clone(),
    }
}

pub async fn unlink_printer_tag(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    require_edit(pool, me, id).await?;
    pool.run(q("UPDATE spools SET printer_tag = NULL WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// Only the owner can delete a spool.
pub async fn delete_spool(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    if access(pool, me, id).await?.0 != Access::Owner {
        return Err(AppError::Forbidden(
            "Only the spool's owner can delete it.".into(),
        ));
    }
    let n = pool
        .run(q("DELETE FROM spools WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_the_dryer_sets_last_dried() {
        let at = |h: u32| {
            Some(chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 1, h, 30, 20).unwrap())
        };
        // Never dried, or dried before this drying began: now is the time.
        assert!(stamp_dried(None, None, None));
        assert!(stamp_dried(at(8), at(8), at(10)));
        assert!(stamp_dried(at(8), at(8), None));
        // The edit form sends the stored time back without its seconds.
        let to_the_minute = at(8).map(|t| t - chrono::Duration::seconds(20));
        assert!(stamp_dried(at(8), to_the_minute, at(10)));
        // The update names another time, or clears it: that's kept.
        assert!(!stamp_dried(at(8), at(12), at(10)));
        assert!(!stamp_dried(at(8), None, at(10)));
        // Set while it was drying: kept.
        assert!(!stamp_dried(at(11), at(11), at(10)));
    }
}
