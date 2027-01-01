//! A print's filament slots: finding the spool, taking the grams, undoing,
//! and adding or removing a filament.

use super::{BY_HAND, get, same_color, split};
use crate::{
    db::{Db, Dec, OptDec, Query, Tx, now, q, upsert},
    error::{AppError, AppResult},
    models::{
        AssignSlot, Measured, Print, PrintSlotStatus, SpoolStatus, WeightAdjustment, WeightEvent,
        WeightEventKind,
    },
    repo::spools,
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// The spool a slicer preset prints from: the one active (or drying) spool of
/// its filament, or failing that its one sealed spool. None when it's unclear.
/// Only your presets, and spools you can change, count.
///
/// With the print's color for that filament, the preset as remembered in that
/// color comes first. Failing that, a preset remembered for any color only
/// picks a spool of that color, so one preset used for many colors never takes
/// from the wrong one.
///
/// Filament only comes off a spool that's in a printer slot: the printer's
/// own when `printer` is known, else any of yours. Spools on the shelf
/// don't count, so a print waits for one to be put in the printer. Without
/// any printers, every spool counts.
pub async fn match_spool(
    pool: &Db,
    me: Uuid,
    profile: &str,
    color: Option<&str>,
    printer: Option<Uuid>,
) -> AppResult<Option<Uuid>> {
    let has_printers: bool = pool
        .scalar(q("SELECT EXISTS (SELECT 1 FROM printers WHERE owner_id = $1)").bind(me))
        .await?;
    let in_printer = match (has_printers, printer) {
        (false, _) => "",
        (true, Some(_)) => {
            " AND EXISTS (SELECT 1 FROM printer_slots ps WHERE ps.spool_id = s.id \
               AND ps.printer_id = $3)"
        }
        (true, None) => {
            " AND EXISTS (SELECT 1 FROM printer_slots ps JOIN printers p ON p.id = ps.printer_id \
               WHERE ps.spool_id = s.id AND p.owner_id = $2)"
        }
    };
    let mut query = q(format!(
        r#"
        SELECT sp.color_hex, f.color_hex, s.id, s.status
        FROM slicer_profiles sp
        JOIN spools s ON s.filament_id = sp.filament_id
        JOIN filaments f ON f.id = s.filament_id
        WHERE sp.owner_id = $2 AND sp.name = $1 AND s.status IN ('active', 'drying', 'sealed')
          AND {}{in_printer}
        "#,
        crate::repo::spool_editable("s.owner_id", "s.location_id", "$2")
    ))
    .bind(profile)
    .bind(me);
    if has_printers && let Some(p) = printer {
        query = query.bind(p);
    }
    let rows: Vec<(String, Option<String>, Uuid, SpoolStatus)> = pool.all(query).await?;
    let candidates: Vec<(Uuid, SpoolStatus)> = match color.and_then(crate::gcode::hex_color) {
        Some(color) => {
            // The preset remembered in this color wins; one remembered for
            // any color (exported from Rollcall) needs a spool of this color.
            let in_color: Vec<_> = rows
                .iter()
                .filter(|r| !r.0.is_empty() && same_color(&r.0, &color))
                .map(|r| (r.2, r.3))
                .collect();
            if in_color.is_empty() {
                rows.iter()
                    .filter(|r| {
                        r.0.is_empty() && r.1.as_deref().is_some_and(|c| same_color(c, &color))
                    })
                    .map(|r| (r.2, r.3))
                    .collect()
            } else {
                in_color
            }
        }
        None => rows.iter().map(|r| (r.2, r.3)).collect(),
    };
    let open: Vec<Uuid> = candidates
        .iter()
        .filter(|r| r.1 != SpoolStatus::Sealed)
        .map(|r| r.0)
        .collect();
    let sealed: Vec<Uuid> = candidates
        .iter()
        .filter(|r| r.1 == SpoolStatus::Sealed)
        .map(|r| r.0)
        .collect();
    Ok(match (open.as_slice(), sealed.as_slice()) {
        ([one], _) => Some(*one),
        ([], [one]) => Some(*one),
        _ => None,
    })
}

#[derive(sqlx::FromRow)]
struct SlotRow {
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    status: PrintSlotStatus,
    print_name: String,
    weight_event_id: Option<i64>,
}

fn slot_query(print_id: Uuid, slot: i16) -> Query {
    q(r#"
        SELECT ps.grams, ps.status, p.name AS print_name, ps.weight_event_id
        FROM print_slots ps JOIN prints p ON p.id = ps.print_id
        WHERE ps.print_id = $1 AND ps.slot = $2
        "#)
    .bind(print_id)
    .bind(slot)
}

async fn slot_row(pool: &Db, print_id: Uuid, slot: i16) -> AppResult<SlotRow> {
    pool.opt(slot_query(print_id, slot))
        .await?
        .ok_or(AppError::NotFound("print slot"))
}

/// A slot that isn't waiting for a spool any more.
pub(super) fn taken() -> AppError {
    AppError::Conflict("this filament is already logged or skipped; undo it first".into())
}

/// A slot that changed between a request reading it and changing it.
pub(super) fn changed() -> AppError {
    AppError::Conflict(
        "this filament was just changed from somewhere else; reload and try again".into(),
    )
}

/// How a slot's grams come off its spool: the note for the weight history,
/// who measured them, and whether to ask before the spool is used up (see
/// `WeightAdjustment::allow_empty`).
#[derive(Clone, Copy)]
pub(super) struct Taking<'a> {
    pub(super) note: &'a str,
    pub(super) measured: Measured,
    pub(super) allow_empty: Option<bool>,
}

impl<'a> Taking<'a> {
    /// Grams a slicer or printer gave, taken as they are.
    pub(super) fn measured(note: &'a str) -> Self {
        Self {
            note,
            measured: Measured::BySlicer,
            allow_empty: None,
        }
    }
}

/// Takes a slot's grams off a spool, and writes down with the slot what the
/// filament is and costs now. Inside the transaction that claimed the slot.
pub(super) async fn take_in(
    tx: &mut Tx,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
    grams: Decimal,
    print_name: &str,
    taking: Taking<'_>,
) -> AppResult<WeightEvent> {
    // Weights are kept to 0.01 g; never round a real use down to nothing.
    let grams = grams.round_dp(2).max(Decimal::new(1, 2));
    let event = spools::adjust_weight_in(
        tx,
        spool_id,
        WeightAdjustment {
            kind: WeightEventKind::Print,
            delta_g: Some(-grams),
            gross_reading_g: None,
            print_name: Some(print_name.into()),
            note: Some(taking.note.into()),
            undoes: None,
            allow_empty: taking.allow_empty,
            measured: taking.measured,
        },
    )
    .await?;
    crate::repo::snapshots::slot_taken(tx, print_id, slot, spool_id, grams, event.id).await?;
    Ok(event)
}

/// Gives back what a print's weight event took from a spool. None when it
/// took nothing (its spool was empty). Inside the transaction that released
/// the slot.
pub(super) async fn give_back_in(
    tx: &mut Tx,
    spool_id: Uuid,
    delta: Decimal,
    event_id: i64,
    print_name: &str,
) -> AppResult<Option<WeightEvent>> {
    if delta.is_zero() {
        return Ok(None);
    }
    let back = spools::adjust_weight_in(
        tx,
        spool_id,
        WeightAdjustment {
            kind: WeightEventKind::Correction,
            delta_g: Some(-delta),
            gross_reading_g: None,
            print_name: None,
            note: Some(format!("Undo print: {print_name}")),
            undoes: Some(event_id),
            allow_empty: None,
            measured: Measured::BySlicer,
        },
    )
    .await?;
    Ok(Some(back))
}

/// Deducts a pending slot's grams from the spool. The slot is claimed and
/// the spool's weight changed in one transaction: of two requests for the
/// same slot at the same moment, one takes the filament and the other is
/// told the slot is taken, and a failure partway leaves both as they were.
pub(super) async fn log_slot(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
    taking: Taking<'_>,
) -> AppResult<spools::WeightChange> {
    // Checked here for a quick, plain answer; the claim below is what holds.
    let row = slot_row(pool, print_id, slot).await?;
    if row.status != PrintSlotStatus::Pending {
        return Err(taken());
    }
    if row.grams.is_none() {
        return Err(AppError::BadRequest(
            "enter the grams this print used first".into(),
        ));
    }
    spools::require_edit(pool, me, spool_id).await?;

    let mut tx = pool.begin().await?;
    // The spool's row first, then the slot's: see `spools::lock`.
    spools::lock(&mut tx, spool_id).await?;
    let claimed = tx
        .run(
            q(r#"
            UPDATE print_slots SET status = 'logged', spool_id = $3,
                   ran_out_again_at = CASE WHEN ran_out_at IS NULL THEN ran_out_again_at END,
                   ran_out_spool_id = NULL, ran_out_at = NULL
            WHERE print_id = $1 AND slot = $2 AND status = 'pending' AND grams IS NOT NULL
            "#)
            .bind(print_id)
            .bind(slot)
            .bind(spool_id),
        )
        .await?;
    if claimed == 0 {
        return Err(taken());
    }
    // Read again now that the slot can't change under us.
    let row: SlotRow = tx.one(slot_query(print_id, slot)).await?;
    let event = take_in(
        &mut tx,
        print_id,
        slot,
        spool_id,
        row.grams.unwrap_or_default(),
        &row.print_name,
        taking,
    )
    .await?;
    tx.commit().await?;
    Ok(spools::WeightChange {
        spool: spools::get_spool(pool, me, spool_id).await?,
        event,
    })
}

/// Picks the spool for a pending slot, or skips it.
pub async fn assign(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    body: AssignSlot,
) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    if let Some(grams) = body.grams {
        set_grams(pool, print_id, slot, grams).await?;
        if body.spool_id.is_none() && !body.skip {
            return get(pool, me, print_id).await;
        }
    }
    match (body.spool_id, body.skip) {
        (Some(spool_id), false) => {
            let taking = Taking {
                allow_empty: body.allow_empty,
                ..Taking::measured("Logged from the slicer")
            };
            log_slot(pool, me, print_id, slot, spool_id, taking).await?;
            if body.remember.unwrap_or(true) {
                remember_preset(pool, me, print_id, slot, spool_id).await?;
            }
        }
        (None, true) => {
            slot_row(pool, print_id, slot).await?;
            // Only a slot still waiting is skipped: one that was logged at
            // the same moment keeps its spool and its grams.
            let skipped = pool
                .run(
                    q("UPDATE print_slots SET status = 'skipped' \
                       WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
                    .bind(print_id)
                    .bind(slot),
                )
                .await?;
            if skipped == 0 {
                return Err(taken());
            }
        }
        _ => {
            return Err(AppError::BadRequest(
                "give either spool_id or skip: true".into(),
            ));
        }
    }
    get(pool, me, print_id).await
}

/// Remembers that the slot's slicer preset, in the slot's color, is the
/// filament of `spool_id`, so the next print with it is logged by itself.
pub(super) async fn remember_preset(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
) -> AppResult<()> {
    let row: Option<(Option<String>, Option<String>, Uuid)> = pool
        .opt(
            q("SELECT ps.profile_name, ps.color_hex, s.filament_id \
               FROM print_slots ps, spools s \
               WHERE ps.print_id = $1 AND ps.slot = $2 AND s.id = $3")
            .bind(print_id)
            .bind(slot)
            .bind(spool_id),
        )
        .await?;
    let Some((Some(name), color, filament_id)) = row else {
        return Ok(());
    };
    let color = color
        .as_deref()
        .and_then(crate::gcode::hex_color)
        .unwrap_or_default();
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
            .bind(color)
            .bind(filament_id)
            .bind(me)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// Sets the grams of a slot not logged yet, such as one a printer reported
/// without them.
async fn set_grams(pool: &Db, print_id: Uuid, slot: i16, grams: Decimal) -> AppResult<()> {
    if grams <= Decimal::ZERO || grams > Decimal::from(100_000) {
        return Err(AppError::BadRequest(
            "grams must be more than 0 and at most 100000".into(),
        ));
    }
    let row = slot_row(pool, print_id, slot).await?;
    if row.grams != Some(grams.round_dp(2)) && pool.scalar(split::is_part(print_id, slot)).await? {
        return Err(split::part_of_split());
    }
    // Never under a slot that was logged at the same moment: its grams are
    // what its spool gave.
    let set = pool
        .run(
            q("UPDATE print_slots SET grams = $3 \
               WHERE print_id = $1 AND slot = $2 AND status = 'pending'")
            .bind(print_id)
            .bind(slot)
            .bind(grams.round_dp(2)),
        )
        .await?;
    if set == 0 {
        return Err(taken());
    }
    Ok(())
}

/// Turns down what the printer's reports suggested: no spool ran out (or,
/// for the part after a split, not once more). The filament goes on waiting
/// for its spool, with the one that was in the printer picked. Nothing is
/// taken from it.
pub async fn not_ran_out(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    slot_row(pool, print_id, slot).await?;
    // The spool first: MySQL reads columns set earlier in the statement.
    pool.run(
        q("UPDATE print_slots \
           SET spool_id = CASE WHEN status = 'pending' AND ran_out_at IS NOT NULL \
                               THEN coalesce(spool_id, ran_out_spool_id) ELSE spool_id END, \
               ran_out_at = NULL, ran_out_again_at = NULL, ran_out_spool_id = NULL \
           WHERE print_id = $1 AND slot = $2")
        .bind(print_id)
        .bind(slot),
    )
    .await?;
    get(pool, me, print_id).await
}

/// Puts a slot back to pending, adding its grams back to the spool if they
/// were deducted.
pub async fn undo(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    undo_slot(pool, me, print_id, slot, false).await?;
    get(pool, me, print_id).await
}

/// Puts a slot back to pending and gives its grams back, in one
/// transaction: of two undos at the same moment only one gives them back,
/// and the other is told the slot changed. With `remove_print` the print
/// goes in the same transaction (a print logged by hand is only its slot).
pub(super) async fn undo_slot(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    slot: i16,
    remove_print: bool,
) -> AppResult<Option<spools::WeightChange>> {
    let row = slot_row(pool, print_id, slot).await?;
    // The event is gone if its spool was deleted; nothing to give back then.
    let event: Option<(Uuid, Dec)> = match (row.status, row.weight_event_id) {
        (PrintSlotStatus::Logged, Some(event_id)) => {
            pool.opt(
                q("SELECT spool_id, delta_g FROM spool_weight_events WHERE id = $1").bind(event_id),
            )
            .await?
        }
        _ => None,
    };
    if let Some((spool_id, _)) = event {
        spools::require_edit(pool, me, spool_id).await?;
    }

    let mut tx = pool.begin().await?;
    // The spool's row first, then the slot's: see `spools::lock`.
    if let Some((spool_id, _)) = event {
        spools::lock(&mut tx, spool_id).await?;
    }
    // Only the slot as it was read: if another undo got here first, the
    // grams are back already and this one must not add them again.
    let released = tx
        .run(
            q(format!(
                r#"
            UPDATE print_slots SET status = 'pending', spool_id = NULL, weight_event_id = NULL,
                   {clear}
            WHERE print_id = $1 AND slot = $2 AND status = $3
              AND coalesce(weight_event_id, 0) = $4
            "#,
                clear = crate::repo::snapshots::CLEAR_SLOT
            ))
            .bind(print_id)
            .bind(slot)
            .bind(row.status.as_str())
            .bind(row.weight_event_id.unwrap_or(0)),
        )
        .await?;
    if released == 0 {
        return Err(changed());
    }
    // Its spool isn't the one a split found sealed any more.
    split::forget_sealed(&mut tx, print_id, slot).await?;
    let mut undone = None;
    if let (Some((spool_id, delta)), Some(event_id)) = (event, row.weight_event_id) {
        undone = give_back_in(&mut tx, spool_id, delta.0, event_id, &row.print_name)
            .await?
            .map(|back| (spool_id, back));
    }
    if remove_print {
        tx.run(q("DELETE FROM prints WHERE id = $1").bind(print_id))
            .await?;
    }
    tx.commit().await?;
    Ok(match undone {
        Some((spool_id, event)) => Some(spools::WeightChange {
            spool: spools::get_spool(pool, me, spool_id).await?,
            event,
        }),
        None => None,
    })
}

fn already_undone() -> AppError {
    AppError::Conflict("that print was already undone; its filament is back on the spool".into())
}

/// Undoes a weight event that a print logged: a print logged by hand is
/// removed (one of several filaments logged by hand goes back to waiting
/// on the Prints page), and a slicer's or printer's goes back to waiting
/// for a spool.
/// `None` when no print of yours logged that event on that spool.
pub async fn undo_event(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    event_id: i64,
) -> AppResult<Option<spools::WeightChange>> {
    let found: Option<(Uuid, i16, String)> = pool
        .opt(
            q(r#"
            SELECT ps.print_id, ps.slot, p.fingerprint
            FROM print_slots ps JOIN prints p ON p.id = ps.print_id
            WHERE ps.weight_event_id = $1 AND ps.status = 'logged' AND p.owner_id = $2
              AND ps.spool_id = $3
            "#)
            .bind(event_id)
            .bind(me)
            .bind(spool_id),
        )
        .await?;
    let Some((print_id, slot, fingerprint)) = found else {
        // What was left on a spool that ran out during a print.
        if let Some(change) = split::undo_emptied(pool, me, spool_id, event_id).await? {
            return Ok(Some(change));
        }
        // A print's event that no print holds any more was undone already
        // (its filament is back), so it isn't a plain correction to make.
        let undone: bool = pool
            .scalar(
                q(r#"
                SELECT EXISTS (
                    SELECT 1 FROM spool_weight_events e
                    WHERE e.id = $1 AND e.spool_id = $2 AND e.kind = 'print'
                      AND NOT EXISTS (SELECT 1 FROM print_slots ps
                                      WHERE ps.weight_event_id = e.id AND ps.status = 'logged'))
                "#)
                .bind(event_id)
                .bind(spool_id),
            )
            .await?;
        if undone {
            return Err(already_undone());
        }
        return Ok(None);
    };
    // A print logged by hand with one filament is only that filament; with
    // several, the others stay logged, so the print stays too.
    let filaments: i64 = pool
        .scalar(q("SELECT count(*) FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let by_hand = fingerprint.starts_with(BY_HAND) && filaments <= 1;
    let change = match undo_slot(pool, me, print_id, slot, by_hand).await {
        // Another undo removed the print between finding it and here.
        Err(AppError::NotFound("print slot")) => return Err(already_undone()),
        other => other?,
    };
    Ok(match change {
        Some(change) => Some(change),
        // It took nothing (its spool was empty), so nothing came back: the
        // answer is the spool as it is, with the print's own event.
        None => match spools::weight_event(pool, event_id).await? {
            Some(event) => Some(spools::WeightChange {
                spool: spools::get_spool(pool, me, spool_id).await?,
                event,
            }),
            None => None,
        },
    })
}

/// A print never has more filaments than this.
pub(super) const MAX_SLOTS: i16 = 32;

/// Adds a filament to a print by hand, for one the slicer or the printer
/// didn't report. It waits on the Prints page for its grams and spool.
pub async fn add_slot(pool: &Db, me: Uuid, print_id: Uuid) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let slots: Vec<i16> = pool
        .column(q("SELECT slot FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let next = slots.iter().copied().max().unwrap_or(0) + 1;
    if next > MAX_SLOTS {
        return Err(AppError::BadRequest(format!(
            "a print can have at most {MAX_SLOTS} filaments"
        )));
    }
    pool.run(
        q("INSERT INTO print_slots (print_id, slot, grams) VALUES ($1, $2, NULL)")
            .bind(print_id)
            .bind(next),
    )
    .await?;
    get(pool, me, print_id).await
}

/// Takes a filament that hasn't been logged off a print. A print keeps at
/// least one: the count and the removal happen in one transaction that
/// holds the print's row, so of two requests that each take one of a
/// print's last two filaments at the same moment, the second is refused.
pub async fn remove_slot(pool: &Db, me: Uuid, print_id: Uuid, slot: i16) -> AppResult<Print> {
    get(pool, me, print_id).await?;
    let mut tx = pool.begin().await?;
    // Writing the print's row locks it until the transaction ends (and on
    // SQLite makes this the one writer), so the filaments counted below are
    // still the print's filaments when one of them goes.
    tx.run(q("UPDATE prints SET name = name WHERE id = $1").bind(print_id))
        .await?;
    let slots: Vec<(i16, PrintSlotStatus)> = tx
        .all(q("SELECT slot, status FROM print_slots WHERE print_id = $1").bind(print_id))
        .await?;
    let Some((_, status)) = slots.iter().find(|(n, _)| *n == slot) else {
        return Err(AppError::NotFound("print slot"));
    };
    if *status == PrintSlotStatus::Logged {
        return Err(AppError::Conflict(
            "this filament is already logged; undo it first".into(),
        ));
    }
    if tx.scalar(split::is_part(print_id, slot)).await? {
        return Err(split::part_of_split());
    }
    if slots.len() <= 1 {
        return Err(AppError::Conflict(
            "a print needs at least one filament".into(),
        ));
    }
    // Not one that was logged at the same moment: its grams would be gone
    // from the spool with nothing left to undo.
    let removed = tx
        .run(
            q("DELETE FROM print_slots WHERE print_id = $1 AND slot = $2 AND status <> 'logged'")
                .bind(print_id)
                .bind(slot),
        )
        .await?;
    if removed == 0 {
        return Err(changed());
    }
    tx.commit().await?;
    get(pool, me, print_id).await
}
