//! One filament of a print split between the spool that ran out partway and
//! the one that finished it, putting the two back together, and adding the
//! parts up for a print logged again.
//!
//! The part from the second spool is a slot of its own, with `split_from`
//! the slot it was split from. A slot is split once; its new part can be
//! split again, so the parts are a chain from the print's own filament to
//! the spool that finished it. What undoing a split needs is kept on the new
//! part: see migration `split_slots`.

use super::{
    MAX_SLOTS, Taking, get,
    slots::{changed, give_back_in, remember_preset, take_in},
};
use crate::{
    db::{Db, Dec, OptDec, Query, Tx, q},
    error::{AppError, AppResult},
    models::{
        Measured, Print, PrintSlot, PrintSlotStatus, SplitSlot, SpoolStatus, WeightAdjustment,
        WeightEvent, WeightEventKind,
    },
    repo::{snapshots, spools},
};
use rust_decimal::Decimal;
use std::collections::BTreeSet;
use uuid::Uuid;

/// A slot, with what a split of it, or undoing one, goes by.
#[derive(sqlx::FromRow)]
struct Part {
    slot: i16,
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    status: PrintSlotStatus,
    profile_name: Option<String>,
    filament_type: Option<String>,
    color_hex: Option<String>,
    spool_id: Option<Uuid>,
    weight_event_id: Option<i64>,
    printer_slot: Option<i16>,
    printer_slot_label: Option<String>,
    split_from: Option<i16>,
    emptied_event_id: Option<i64>,
    split_spool_id: Option<Uuid>,
    ran_out_was_sealed: bool,
    finished_was_sealed: bool,
    ran_out_at: Option<i16>,
    ran_out_again_at: Option<i16>,
    print_name: String,
    awaiting_print: bool,
}

fn parts_query(print_id: Uuid) -> Query {
    q(r#"
        SELECT ps.slot, ps.grams, ps.status, ps.profile_name, ps.filament_type, ps.color_hex,
               ps.spool_id, ps.weight_event_id, ps.printer_slot, ps.printer_slot_label, ps.split_from,
               ps.emptied_event_id, ps.split_spool_id, ps.ran_out_was_sealed,
               ps.finished_was_sealed, ps.ran_out_at, ps.ran_out_again_at, p.name AS print_name, p.awaiting_print
        FROM print_slots ps JOIN prints p ON p.id = ps.print_id
        WHERE ps.print_id = $1
        ORDER BY ps.slot
        "#)
    .bind(print_id)
}

/// The spool a weight event is about and what it changed. None once the
/// event is gone with its spool.
async fn event_of(pool: &Db, id: Option<i64>) -> AppResult<Option<(Uuid, Decimal)>> {
    let Some(id) = id else { return Ok(None) };
    let found: Option<(Uuid, Dec)> = pool
        .opt(q("SELECT spool_id, delta_g FROM spool_weight_events WHERE id = $1").bind(id))
        .await?;
    Ok(found.map(|(spool, delta)| (spool, delta.0)))
}

/// Locks the spools, in one order whoever asks, then the print: see
/// `spools::lock`. The spools are checked again now that neither they nor
/// their shares can change.
async fn lock_all(tx: &mut Tx, me: Uuid, spools: &BTreeSet<Uuid>, print_id: Uuid) -> AppResult<()> {
    for id in spools {
        spools::lock(tx, *id).await?;
    }
    tx.run(q("UPDATE prints SET name = name WHERE id = $1").bind(print_id))
        .await?;
    for id in spools {
        spools::require_edit_in(tx, me, *id).await?;
    }
    Ok(())
}

/// Whether a spool is still sealed, never opened.
async fn is_sealed(tx: &mut Tx, spool_id: Uuid) -> AppResult<bool> {
    let status: SpoolStatus = tx
        .one::<(SpoolStatus,)>(q("SELECT status FROM spools WHERE id = $1").bind(spool_id))
        .await?
        .0;
    let opened: bool = tx
        .scalar(q("SELECT opened_at IS NOT NULL FROM spools WHERE id = $1").bind(spool_id))
        .await?;
    Ok(status == SpoolStatus::Sealed && !opened)
}

/// Changes a spool's weight for a split without a print having used it:
/// what was left on the spool that ran out goes, or comes back. The usage
/// stats count it as other use, like any other correction, never as what
/// the print used.
async fn correct(
    tx: &mut Tx,
    spool_id: Uuid,
    delta: Decimal,
    note: String,
    undoes: Option<i64>,
) -> AppResult<WeightEvent> {
    let event = spools::adjust_weight_in(
        tx,
        spool_id,
        WeightAdjustment {
            kind: WeightEventKind::Correction,
            delta_g: Some(delta),
            gross_reading_g: None,
            print_name: None,
            note: Some(note),
            undoes,
            allow_empty: None,
            measured: Measured::BySlicer,
        },
    )
    .await?;
    snapshots::other_use(tx, &event).await?;
    Ok(event)
}

/// Splits one of a print's filaments: `finished_grams` came from the spool
/// that finished the print and the rest from the one that ran out. What a
/// logged filament took is given back first. All in one transaction, so it
/// happens whole or not at all, and of two splits at the same moment one is
/// told the filament changed.
pub async fn split(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    body: &SplitSlot,
) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let parts: Vec<Part> = pool.all(parts_query(print_id)).await?;
    let part = parts
        .iter()
        .find(|p| p.slot == slot)
        .ok_or(AppError::NotFound("print slot"))?;
    if part.awaiting_print {
        return Err(AppError::Conflict(
            "This print isn't printed yet, so nothing ran out.".into(),
        ));
    }
    if part.status == PrintSlotStatus::Skipped {
        return Err(AppError::Conflict(
            "This filament is skipped; undo that first.".into(),
        ));
    }
    if parts.iter().any(|p| p.split_from == Some(slot)) {
        return Err(AppError::Conflict(
            "This filament is already split. Split the part from the spool that finished it, or \
             undo the split first."
                .into(),
        ));
    }
    let total = match (part.grams, body.grams.map(|g| g.round_dp(2))) {
        (Some(has), Some(given)) if has != given => {
            return Err(AppError::BadRequest(format!(
                "This filament used {} g, not {} g. Leave grams out, or reload and try again.",
                has.normalize(),
                given.normalize()
            )));
        }
        (Some(has), _) => has,
        (None, Some(given)) if given > Decimal::ZERO && given <= Decimal::from(100_000) => given,
        (None, Some(_)) => {
            return Err(AppError::BadRequest(
                "grams must be more than 0 and at most 100000".into(),
            ));
        }
        (None, None) => {
            return Err(AppError::BadRequest(
                "enter the grams this print used first".into(),
            ));
        }
    };
    // Weights are kept to 0.01 g. The first part is what's left of the
    // total, so the two always add up to it.
    let new_grams = body.finished_grams.round_dp(2);
    let old_grams = total - new_grams;
    if new_grams <= Decimal::ZERO || old_grams <= Decimal::ZERO {
        return Err(AppError::BadRequest(format!(
            "The grams from the spool that finished it must be more than 0 and less than {} g.",
            total.normalize()
        )));
    }
    let next = parts.iter().map(|p| p.slot).max().unwrap_or(0) + 1;
    if next > MAX_SLOTS {
        return Err(AppError::BadRequest(format!(
            "a print can have at most {MAX_SLOTS} filaments"
        )));
    }

    let took = event_of(pool, part.weight_event_id).await?;
    if part.status == PrintSlotStatus::Logged && took.is_none() {
        return Err(AppError::Conflict(
            "Rollcall no longer has what this filament took from its spool, so it can't be \
             split. Undo it first."
                .into(),
        ));
    }
    let was_on = took.map(|t| t.0);
    let ran_out = body.ran_out_spool_id.or(was_on).ok_or_else(|| {
        AppError::BadRequest("Say which spool ran out, with ran_out_spool_id.".into())
    })?;
    let finished = body.finished_spool_id;
    if ran_out == finished {
        return Err(AppError::BadRequest(
            "The spool that ran out and the one that finished the print must be different.".into(),
        ));
    }
    let spools: BTreeSet<Uuid> = [Some(ran_out), Some(finished), was_on]
        .into_iter()
        .flatten()
        .collect();
    for id in &spools {
        spools::require_edit(pool, me, *id).await?;
    }

    let mut tx = pool.begin().await?;
    lock_all(&mut tx, me, &spools, print_id).await?;
    // Only the slot as it was read. A split always leaves it logged by an
    // event of its own, so a second one finds nothing here.
    let claimed = tx
        .run(
            q(r#"
            UPDATE print_slots SET status = 'logged', spool_id = $5, weight_event_id = NULL
            WHERE print_id = $1 AND slot = $2 AND status = $3 AND coalesce(weight_event_id, 0) = $4
            "#)
            .bind(print_id)
            .bind(slot)
            .bind(part.status.as_str())
            .bind(part.weight_event_id.unwrap_or(0))
            .bind(ran_out),
        )
        .await?;
    if claimed == 0 {
        return Err(changed());
    }
    // Read again now that neither the slot nor the print's others can change.
    let now: Vec<Part> = tx.all(parts_query(print_id)).await?;
    let same = now
        .iter()
        .find(|p| p.slot == slot)
        .is_some_and(|p| p.grams == part.grams);
    if !same || now.iter().any(|p| p.slot >= next) {
        return Err(changed());
    }
    let kept = match was_on {
        Some(_) => snapshots::kept(&mut tx, print_id, slot).await?,
        None => None,
    };
    tx.run(
        q("UPDATE print_slots SET grams = $3 WHERE print_id = $1 AND slot = $2")
            .bind(print_id)
            .bind(slot)
            .bind(old_grams),
    )
    .await?;

    let name = &part.print_name;
    if let (Some((spool, delta)), Some(event)) = (took, part.weight_event_id) {
        give_back_in(&mut tx, spool, delta, event, name).await?;
    }
    let ran_out_was_sealed = is_sealed(&mut tx, ran_out).await?;
    let finished_was_sealed = is_sealed(&mut tx, finished).await?;
    // Of an entry of several spools only the one in use ran out; the
    // unopened ones are still full.
    let holds: Holds = tx
        .one(
            q("SELECT remaining_weight_g, initial_weight_g, spool_count FROM spools WHERE id = $1")
                .bind(ran_out),
        )
        .await?;
    let unopened = spools::unopened_weight(
        holds.remaining_weight_g,
        spools::per_spool(holds.initial_weight_g, holds.spool_count),
        holds.spool_count,
    );

    let taking = Taking::measured("Ran out partway");
    let event = take_in(&mut tx, print_id, slot, ran_out, old_grams, name, taking).await?;
    let left = unopened - event.weight_after_g;
    let emptied = if body.emptied.unwrap_or(true) && !left.is_zero() {
        let note = format!("Ran out during {name}");
        Some(correct(&mut tx, ran_out, left, note, None).await?.id)
    } else {
        None
    };

    tx.run(
        q(r#"
        INSERT INTO print_slots
            (print_id, slot, grams, profile_name, filament_type, color_hex, status, spool_id,
             printer_slot, printer_slot_label, split_from, emptied_event_id, split_spool_id,
             ran_out_was_sealed, finished_was_sealed, ran_out_again_at)
        VALUES ($1, $2, $3, $4, $5, $6, 'logged', $7, $8, $9, $10, $11, $12, $13, $14, $15)
        "#)
        .bind(print_id)
        .bind(next)
        .bind(new_grams)
        .bind(&part.profile_name)
        .bind(&part.filament_type)
        .bind(&part.color_hex)
        .bind(finished)
        .bind(part.printer_slot)
        .bind(&part.printer_slot_label)
        .bind(slot)
        .bind(emptied)
        .bind(was_on)
        .bind(ran_out_was_sealed)
        .bind(finished_was_sealed)
        // This spool ran out too: said on its own part, to split that.
        .bind(part.ran_out_at.and(part.ran_out_again_at)),
    )
    .await?;
    let taking = Taking::measured("Finished a print another spool ran out on");
    take_in(&mut tx, print_id, next, finished, new_grams, name, taking).await?;
    // The part still on the spool it was logged on keeps what it cost then.
    if let Some(kept) = &kept {
        if was_on == Some(ran_out) {
            snapshots::keep(&mut tx, print_id, slot, ran_out, old_grams, kept).await?;
        } else if was_on == Some(finished) {
            snapshots::keep(&mut tx, print_id, next, finished, new_grams, kept).await?;
        }
    }
    tx.commit().await?;
    // As when a spool is picked for a waiting filament: the one the print
    // was started with.
    if was_on.is_none() && body.remember.unwrap_or(true) {
        remember_preset(pool, me, print_id, slot, ran_out).await?;
    }
    get(pool, me, print_id).await
}

#[derive(sqlx::FromRow)]
struct Holds {
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
}

/// Puts a split back together: `slot` is the part from the spool that
/// finished the print. Both spools get back what the split took from them,
/// the one that ran out also what was left on it, and the filament is as it
/// was before the split: taken from the spool it was on, or waiting.
pub async fn unsplit(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let parts: Vec<Part> = pool.all(parts_query(print_id)).await?;
    let find = |n: i16| parts.iter().find(|p| p.slot == n);
    let new = find(slot).ok_or(AppError::NotFound("print slot"))?;
    let Some(from) = new.split_from else {
        return Err(AppError::Conflict(
            "This filament wasn't split from another one.".into(),
        ));
    };
    if parts.iter().any(|p| p.split_from == Some(slot)) {
        return Err(AppError::Conflict(
            "This part was split again. Undo that split first.".into(),
        ));
    }
    let old = find(from).ok_or_else(changed)?;
    let total = match (old.grams, new.grams) {
        (Some(a), Some(b)) => a + b,
        _ => return Err(changed()),
    };
    let old_took = event_of(pool, old.weight_event_id).await?;
    let new_took = event_of(pool, new.weight_event_id).await?;
    let emptied = event_of(pool, new.emptied_event_id).await?;
    // A spool merged into another entry since leaves its history behind, so
    // what the part took can't be given back. (A deleted spool is gone
    // itself, and gets nothing back, as when a print is undone.)
    for (p, took) in [(old, old_took), (new, new_took)] {
        if p.status == PrintSlotStatus::Logged && p.spool_id.is_some() && took.is_none() {
            return Err(AppError::Conflict(
                "One of the spools was merged into another entry since, and what it gave went \
                 with it, so this split can't be undone."
                    .into(),
            ));
        }
    }
    let before = new.split_spool_id;
    let spools: BTreeSet<Uuid> = [old_took, new_took, emptied]
        .into_iter()
        .flatten()
        .map(|e| e.0)
        .chain(before)
        .collect();
    for id in &spools {
        spools::require_edit(pool, me, *id).await?;
    }

    let mut tx = pool.begin().await?;
    lock_all(&mut tx, me, &spools, print_id).await?;
    // Only the two parts as they were read: if another undo got here first,
    // everything is back already.
    for p in [old, new] {
        let released = tx
            .run(
                q(r#"
                UPDATE print_slots SET status = 'pending', weight_event_id = NULL,
                       emptied_event_id = CASE WHEN slot = $6 THEN NULL ELSE emptied_event_id END
                WHERE print_id = $1 AND slot = $2 AND status = $3
                  AND coalesce(weight_event_id, 0) = $4 AND coalesce(emptied_event_id, 0) = $5
                "#)
                .bind(print_id)
                .bind(p.slot)
                .bind(p.status.as_str())
                .bind(p.weight_event_id.unwrap_or(0))
                .bind(p.emptied_event_id.unwrap_or(0))
                .bind(slot),
            )
            .await?;
        if released == 0 {
            return Err(changed());
        }
    }
    // What a part still on the spool from before the split cost.
    let mut kept = None;
    for (p, took) in [(old, old_took), (new, new_took)] {
        if before.is_some() && took.map(|t| t.0) == before {
            kept = snapshots::kept(&mut tx, print_id, p.slot).await?;
        }
    }
    tx.run(
        q("DELETE FROM print_slots WHERE print_id = $1 AND slot = $2")
            .bind(print_id)
            .bind(slot),
    )
    .await?;
    tx.run(
        q(format!(
            "UPDATE print_slots SET grams = $3, status = $4, spool_id = $5, \
                    ran_out_spool_id = $6, {clear} \
             WHERE print_id = $1 AND slot = $2",
            clear = snapshots::CLEAR_SLOT
        ))
        .bind(print_id)
        .bind(from)
        .bind(total)
        .bind(if before.is_some() {
            PrintSlotStatus::Logged.as_str()
        } else {
            PrintSlotStatus::Pending.as_str()
        })
        // One the printer showed running out waits to be split again, with
        // the same two spools.
        .bind(before.or(old.ran_out_at.and(new.spool_id)))
        .bind(old.ran_out_at.and(old.spool_id)),
    )
    .await?;

    // A spool that was sealed is sealed again, unless something else has
    // changed its weight since: then it really was opened.
    let mut seal = Vec::new();
    for (was_sealed, took, last) in [
        (
            new.ran_out_was_sealed,
            old_took,
            old.weight_event_id.max(new.emptied_event_id),
        ),
        (new.finished_was_sealed, new_took, new.weight_event_id),
    ] {
        if let Some((spool, _)) = took
            && was_sealed
        {
            let latest: Option<i64> = tx
                .scalar(
                    q("SELECT max(id) FROM spool_weight_events WHERE spool_id = $1").bind(spool),
                )
                .await?;
            if latest == last {
                seal.push(spool);
            }
        }
    }
    let name = &new.print_name;
    if let (Some((spool, delta)), Some(event)) = (emptied, new.emptied_event_id) {
        let note = format!("Undo split: {name}");
        correct(&mut tx, spool, -delta, note, Some(event)).await?;
    }
    for (p, took) in [(new, new_took), (old, old_took)] {
        if let (Some((spool, delta)), Some(event)) = (took, p.weight_event_id) {
            give_back_in(&mut tx, spool, delta, event, name).await?;
        }
    }
    if let Some(spool) = before {
        let taking = Taking::measured("Split undone");
        take_in(&mut tx, print_id, from, spool, total, name, taking).await?;
        if let Some(kept) = &kept {
            snapshots::keep(&mut tx, print_id, from, spool, total, kept).await?;
        }
    }
    for spool in seal {
        tx.run(
            q("UPDATE spools SET status = 'sealed', opened_at = NULL \
               WHERE id = $1 AND status = 'active'")
            .bind(spool),
        )
        .await?;
    }
    tx.commit().await?;
    get(pool, me, print_id).await
}

/// Undoes only the emptying of a spool that ran out, from its own history
/// or as its print is deleted: what was left on it comes back and the split
/// stays. Undoing the split then doesn't give it back a second time. None
/// when no split logged that event on that spool.
pub(super) async fn undo_emptied(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    event_id: i64,
) -> AppResult<Option<spools::WeightChange>> {
    let found: Option<(Uuid, i16, String, Dec)> = pool
        .opt(
            q(r#"
            SELECT ps.print_id, ps.slot, p.name, e.delta_g
            FROM print_slots ps
            JOIN prints p ON p.id = ps.print_id
            JOIN spool_weight_events e ON e.id = ps.emptied_event_id
            WHERE ps.emptied_event_id = $1 AND e.spool_id = $2
            "#)
            .bind(event_id)
            .bind(spool_id),
        )
        .await?;
    let Some((print_id, slot, name, delta)) = found else {
        return Ok(None);
    };
    spools::require_edit(pool, me, spool_id).await?;
    let mut tx = pool.begin().await?;
    spools::lock(&mut tx, spool_id).await?;
    let released = tx
        .run(
            q("UPDATE print_slots SET emptied_event_id = NULL \
               WHERE print_id = $1 AND slot = $2 AND emptied_event_id = $3")
            .bind(print_id)
            .bind(slot)
            .bind(event_id),
        )
        .await?;
    if released == 0 {
        return Err(changed());
    }
    let note = format!("Undo running out: {name}");
    let event = correct(&mut tx, spool_id, -delta.0, note, Some(event_id)).await?;
    tx.commit().await?;
    Ok(Some(spools::WeightChange {
        spool: spools::get_spool(pool, me, spool_id).await?,
        event,
    }))
}

/// Gives back what was left on the spools a print's splits emptied.
pub(super) async fn undo_all_emptied(pool: &Db, me: Uuid, print_id: Uuid) -> AppResult<()> {
    let emptied: Vec<(Uuid, i64)> = pool
        .all(
            q("SELECT e.spool_id, e.id FROM print_slots ps \
               JOIN spool_weight_events e ON e.id = ps.emptied_event_id \
               WHERE ps.print_id = $1 ORDER BY e.id DESC")
            .bind(print_id),
        )
        .await?;
    for (spool, event) in emptied {
        undo_emptied(pool, me, spool, event).await?;
    }
    Ok(())
}

/// A change that would leave a split's parts not adding up.
pub(super) fn part_of_split() -> AppError {
    AppError::Conflict("This is part of a split filament; undo the split first.".into())
}

/// Asks whether a slot is one of the parts of a split filament.
pub(super) fn is_part(print_id: Uuid, slot: i16) -> Query {
    q(
        "SELECT EXISTS (SELECT 1 FROM print_slots WHERE print_id = $1 \
       AND (split_from = $2 OR (slot = $2 AND split_from IS NOT NULL)))",
    )
    .bind(print_id)
    .bind(slot)
}

/// A part of a split goes back to waiting by itself, and may then be taken
/// from any spool: undoing the split later doesn't seal that one.
pub(super) async fn forget_sealed(tx: &mut Tx, print_id: Uuid, slot: i16) -> AppResult<()> {
    tx.run(
        q("UPDATE print_slots SET ran_out_was_sealed = false \
           WHERE print_id = $1 AND split_from = $2")
        .bind(print_id)
        .bind(slot),
    )
    .await?;
    tx.run(
        q("UPDATE print_slots SET finished_was_sealed = false WHERE print_id = $1 AND slot = $2")
            .bind(print_id)
            .bind(slot),
    )
    .await?;
    Ok(())
}

/// The print's own filament a slot is part of, and how many splits lie
/// between them: itself and 0 for one that wasn't split off.
fn root(slots: &[PrintSlot], slot: i16) -> (i16, usize) {
    let mut at = (slot, 0);
    // Each step goes to an earlier split, so there are fewer than slots.
    while at.1 < slots.len()
        && let Some(from) = slots
            .iter()
            .find(|s| s.slot == at.0)
            .and_then(|s| s.split_from)
    {
        at = (from, at.1 + 1);
    }
    at
}

/// A print's filaments by slot, the parts of a split one together in the
/// order they were printed.
pub(super) fn in_order(slots: Vec<PrintSlot>) -> Vec<PrintSlot> {
    if slots.iter().all(|s| s.split_from.is_none()) {
        return slots;
    }
    let keys: Vec<_> = slots.iter().map(|s| root(&slots, s.slot)).collect();
    let mut out: Vec<_> = keys.into_iter().zip(slots).collect();
    out.sort_by_key(|(key, _)| *key);
    out.into_iter().map(|(_, s)| s).collect()
}

/// The filaments of a print as it was sliced, to log it again: the parts of
/// a split one added back together, on the spool that finished it (the
/// others ran out). Only the slots `wanted` picks count. The grams are None
/// when any part's are.
pub(super) fn whole(slots: &[PrintSlot], wanted: impl Fn(&PrintSlot) -> bool) -> Vec<PrintSlot> {
    let mut out: Vec<PrintSlot> = Vec::new();
    for s in slots.iter().filter(|s| wanted(s)) {
        let (slot, _) = root(slots, s.slot);
        match out.iter_mut().find(|o| o.slot == slot) {
            Some(o) => {
                o.grams = o.grams.zip(s.grams).map(|(a, b)| a + b);
                o.spool_id = s.spool_id;
            }
            None => out.push(PrintSlot { slot, ..s.clone() }),
        }
    }
    out
}
