//! Weight changes: deductions, weigh-ins and corrections, the events they log,
//! and the status a spool has afterwards.

use super::{MAX_OVERFILL, access, get_spool, per_spool, require_edit_in, unopened_weight};
use crate::{
    db::{Db, Dec, OptDec, Tx, now, q},
    error::{AppError, AppResult},
    models::{
        Measured, SpoolStatus, SpoolView, WeightAdjustment, WeightEvent, WeightEventKind, trim_opt,
    },
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Result of a weight change: the updated spool and the logged event.
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct WeightChange {
    pub spool: SpoolView,
    pub event: WeightEvent,
}

#[derive(sqlx::FromRow)]
pub(super) struct CurrentWeight {
    #[sqlx(try_from = "Dec")]
    pub(super) remaining_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    pub(super) initial_weight_g: Decimal,
    #[sqlx(try_from = "OptDec")]
    pub(super) tare_weight_g: Option<Decimal>,
    pub(super) status: SpoolStatus,
    #[sqlx(try_from = "i32")]
    pub(super) spool_count: u32,
}

const EVENT_COLUMNS: &str = "id, spool_id, kind, delta_g, weight_after_g, gross_reading_g, \
                             print_name, note, created_at";

/// Applies a deduction, correction or scale reading in one transaction,
/// logging the event and moving the status along (sealed → active → empty).
pub async fn adjust_weight(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    input: WeightAdjustment,
) -> AppResult<WeightChange> {
    let mut tx = pool.begin().await?;
    // Checked against the locked row, and the share and printer slot it
    // rests on locked as well, so a spool unshared or taken out of its
    // printer while this runs isn't changed all the same.
    lock(&mut tx, spool_id).await?;
    require_edit_in(&mut tx, me, spool_id).await?;
    if matches!(
        input.kind,
        WeightEventKind::QuickAdjust | WeightEventKind::Print
    ) {
        check_in_printer(&mut tx, spool_id).await?;
    }
    let event = adjust_weight_in(&mut tx, spool_id, input).await?;
    // No print explains this change, so the usage stats count it as
    // filament used some other way. (A print's own changes go through
    // `adjust_weight_in` and are counted on the print.)
    crate::repo::snapshots::other_use(&mut tx, &event).await?;
    tx.commit().await?;
    Ok(WeightChange {
        spool: get_spool(pool, me, spool_id).await?,
        event,
    })
}

/// Filament comes off a spool only while it's in a printer: one on the
/// shelf (in no printer slot) has to be put in one first, so a deduction
/// can't come off a box of sealed spools or one in a dry box. Weighing it
/// and setting what's left still work anywhere. Someone with no printers
/// at all has no slots to put a spool in, so it doesn't apply to them.
pub(crate) async fn check_in_printer(tx: &mut Tx, spool_id: Uuid) -> AppResult<()> {
    let has_printers: bool = tx
        .scalar(
            q(
                "SELECT EXISTS (SELECT 1 FROM printers p JOIN spools s ON s.owner_id = p.owner_id \
                              WHERE s.id = $1)",
            )
            .bind(spool_id),
        )
        .await?;
    // Locked, so taking it out of its printer waits for this transaction.
    let in_slot = !tx
        .column::<Uuid>(
            q(format!(
                "SELECT printer_id FROM printer_slots WHERE spool_id = $1{}",
                crate::db::for_update(tx.backend())
            ))
            .bind(spool_id),
        )
        .await?
        .is_empty();
    if has_printers && !in_slot {
        return Err(AppError::Conflict(
            "This spool isn't loaded in a printer. Load it into a printer slot first: filament \
             only comes off a spool that's in a printer. To correct its weight, weigh it or set \
             what's left."
                .into(),
        ));
    }
    Ok(())
}

/// Locks a spool's row until the transaction ends, by writing it. A
/// transaction that changes a spool and something that points at it (a
/// print's slot) takes this lock first and the other row second, always in
/// that order, so two of them can't wait on each other. On SQLite it also
/// makes the transaction a writer from its first statement, so it queues
/// behind another writer rather than failing when it tries to become one.
pub(crate) async fn lock(tx: &mut Tx, spool_id: Uuid) -> AppResult<()> {
    let n = tx
        .run(
            q("UPDATE spools SET updated_at = $2 WHERE id = $1")
                .bind(spool_id)
                .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    Ok(())
}

/// [`adjust_weight`] inside the caller's transaction, so the weight changes
/// together with whatever else the caller writes, or not at all. The caller
/// checks that the account may change the spool, commits, and reads the
/// spool afterwards. Returns the logged event.
pub(crate) async fn adjust_weight_in(
    tx: &mut Tx,
    spool_id: Uuid,
    input: WeightAdjustment,
) -> AppResult<WeightEvent> {
    let at = now();
    // Writing the row first locks it until the transaction ends.
    lock(tx, spool_id).await?;
    let cur: CurrentWeight = tx
        .opt(
            q(r#"
        SELECT remaining_weight_g, initial_weight_g, tare_weight_g, status, spool_count
        FROM spools WHERE id = $1
        "#)
            .bind(spool_id),
        )
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    check_adjustment(&input, &cur)?;

    let mut target = compute_new_weight(
        input.kind,
        cur.remaining_weight_g,
        cur.tare_weight_g,
        input.delta_g,
        input.gross_reading_g,
    )?;
    if input.kind == WeightEventKind::WeighIn {
        // The scale holds the spool in use; the unopened ones are still full.
        target += unopened_weight(
            cur.remaining_weight_g,
            per_spool(cur.initial_weight_g, cur.spool_count),
            cur.spool_count,
        );
    }
    let max = (cur.initial_weight_g * MAX_OVERFILL).round_dp(2);
    if target > max {
        return Err(AppError::BadRequest(format!(
            "remaining weight {target} g would exceed {max} g (initial weight + 10%); \
             fix the initial weight first"
        )));
    }
    let delta = target - cur.remaining_weight_g;
    let new_status = next_status(cur.status, target, delta);

    tx.run(
        q(r#"
        UPDATE spools SET
            remaining_weight_g = $2,
            status     = $3,
            opened_at  = CASE WHEN $3 IN ('active', 'drying', 'empty')
                              THEN coalesce(opened_at, $4) ELSE opened_at END,
            emptied_at = CASE WHEN $3 = 'empty' THEN coalesce(emptied_at, $4) END,
            last_checked_at = CASE WHEN $5 THEN $4 ELSE last_checked_at END,
            updated_at = $4
        WHERE id = $1
        "#)
        .bind(spool_id)
        .bind(target)
        .bind(new_status)
        .bind(at)
        // A weigh-in had the spool in hand: it counts as checked.
        .bind(input.kind == WeightEventKind::WeighIn),
    )
    .await?;
    // Used up while drying: the drying session ends with it.
    if cur.status == SpoolStatus::Drying && new_status != SpoolStatus::Drying {
        crate::repo::drying::end_left(tx, spool_id, at).await?;
    }

    let event_id = log_event(
        tx,
        spool_id,
        input.kind,
        delta,
        target,
        input.gross_reading_g,
        trim_opt(input.print_name),
        trim_opt(input.note),
    )
    .await?;
    Ok(tx
        .one(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events WHERE id = $1"
            ))
            .bind(event_id),
        )
        .await?)
}

/// Refuses what can't be right, and asks before a spool is used up when the
/// request says to (`WeightAdjustment::allow_empty`). Checked with the
/// spool's row locked, so it holds against a change from somewhere else.
fn check_adjustment(input: &WeightAdjustment, cur: &CurrentWeight) -> AppResult<()> {
    let ask = input.allow_empty == Some(false);
    let whole = |g: Decimal| g.round_dp(1).normalize();
    match input.kind {
        WeightEventKind::WeighIn => {
            let Some(gross) = input.gross_reading_g else {
                return Ok(());
            };
            if gross < Decimal::ZERO {
                return Err(AppError::BadRequest(
                    "A scale reading can't be less than 0 g.".into(),
                ));
            }
            if let Some(tare) = cur.tare_weight_g
                && ask
                && gross <= tare
            {
                return Err(would_empty(
                    format!(
                        "{} g is no more than the empty spool weighs ({} g), so this would \
                         mark the spool as used up.",
                        whole(gross),
                        whole(tare)
                    ),
                    cur.remaining_weight_g,
                ));
            }
        }
        WeightEventKind::Print | WeightEventKind::QuickAdjust | WeightEventKind::Correction => {
            let Some(delta) = input.delta_g.filter(|d| *d < Decimal::ZERO) else {
                return Ok(());
            };
            let ever = (cur.initial_weight_g * MAX_OVERFILL).round_dp(2);
            if input.measured == Measured::ByHand && -delta > ever {
                return Err(AppError::BadRequest(format!(
                    "{} g is more than this spool ever held ({} g). Check the number.",
                    whole(-delta),
                    whole(cur.initial_weight_g)
                )));
            }
            if ask && input.kind != WeightEventKind::Correction && -delta > cur.remaining_weight_g {
                return Err(would_empty(
                    format!(
                        "Only {} g is left on this spool, less than the {} g to take.",
                        whole(cur.remaining_weight_g),
                        whole(-delta)
                    ),
                    cur.remaining_weight_g,
                ));
            }
        }
        WeightEventKind::Initial => {}
    }
    Ok(())
}

/// The answer to a change that would use a spool up, when the request
/// asked to be told first.
pub(super) fn would_empty(message: String, remaining: Decimal) -> AppError {
    AppError::Ask {
        code: "would_empty",
        message,
        data: serde_json::json!({ "remaining_g": remaining }),
    }
}

/// Adds a row to the weight log and returns its id. Call inside the
/// transaction that changed the spool, which keeps the spool row locked.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn log_event(
    tx: &mut Tx,
    spool_id: Uuid,
    kind: WeightEventKind,
    delta: Decimal,
    weight_after: Decimal,
    gross_reading: Option<Decimal>,
    print_name: Option<String>,
    note: Option<String>,
) -> AppResult<i64> {
    tx.run(
        q(r#"
        INSERT INTO spool_weight_events
            (spool_id, kind, delta_g, weight_after_g, gross_reading_g, print_name, note, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#)
        .bind(spool_id)
        .bind(kind)
        .bind(delta)
        .bind(weight_after)
        .bind(gross_reading)
        .bind(print_name)
        .bind(note)
        .bind(now()),
    )
    .await?;
    Ok(tx
        .scalar(q("SELECT max(id) FROM spool_weight_events WHERE spool_id = $1").bind(spool_id))
        .await?)
}

/// One row of the weight log.
pub(crate) async fn weight_event(pool: &Db, id: i64) -> AppResult<Option<WeightEvent>> {
    Ok(pool
        .opt(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events WHERE id = $1"
            ))
            .bind(id),
        )
        .await?)
}

pub async fn weight_history(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    limit: i64,
) -> AppResult<Vec<WeightEvent>> {
    access(pool, me, spool_id).await?;
    Ok(pool
        .all(
            q(format!(
                r#"
        SELECT {EVENT_COLUMNS}
        FROM spool_weight_events
        WHERE spool_id = $1
        ORDER BY created_at DESC, id DESC
        LIMIT $2
        "#
            ))
            .bind(spool_id)
            .bind(limit.clamp(1, 500)),
        )
        .await?)
}

/// Pure weight math, kept separate so it is unit-testable without a database.
pub fn compute_new_weight(
    kind: WeightEventKind,
    current: Decimal,
    tare: Option<Decimal>,
    delta: Option<Decimal>,
    gross: Option<Decimal>,
) -> AppResult<Decimal> {
    let raw = match kind {
        WeightEventKind::WeighIn => {
            let gross = gross.ok_or_else(|| {
                AppError::BadRequest("gross_reading_g is required for weigh_in".into())
            })?;
            let tare = tare.ok_or_else(|| {
                AppError::BadRequest("set the spool's tare weight before weighing in".into())
            })?;
            gross - tare
        }
        WeightEventKind::Initial => {
            return Err(AppError::BadRequest(
                "initial events are created automatically".into(),
            ));
        }
        WeightEventKind::Print | WeightEventKind::QuickAdjust | WeightEventKind::Correction => {
            let delta = delta
                .filter(|d| !d.is_zero())
                .ok_or_else(|| AppError::BadRequest("delta_g must be a non-zero number".into()))?;
            if kind != WeightEventKind::Correction && delta > Decimal::ZERO {
                return Err(AppError::BadRequest(
                    "print and quick_adjust deduct weight; send a negative delta_g".into(),
                ));
            }
            current + delta
        }
    };
    // Hundredths of a gram, as slicers show them.
    Ok(raw.max(Decimal::ZERO).round_dp(2))
}

fn next_status(current: SpoolStatus, new_weight: Decimal, delta: Decimal) -> SpoolStatus {
    if new_weight.is_zero() {
        return SpoolStatus::Empty;
    }
    match current {
        SpoolStatus::Sealed if delta < Decimal::ZERO => SpoolStatus::Active,
        SpoolStatus::Empty => SpoolStatus::Active,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn deduction_clamps_at_zero() {
        let w = compute_new_weight(
            WeightEventKind::QuickAdjust,
            dec!(30),
            None,
            Some(dec!(-50)),
            None,
        )
        .unwrap();
        assert_eq!(w, dec!(0));
    }

    #[test]
    fn weigh_in_subtracts_tare() {
        let w = compute_new_weight(
            WeightEventKind::WeighIn,
            dec!(900),
            Some(dec!(250)),
            None,
            Some(dec!(1012.4)),
        )
        .unwrap();
        assert_eq!(w, dec!(762.4));
    }

    #[test]
    fn weigh_in_needs_tare() {
        assert!(
            compute_new_weight(
                WeightEventKind::WeighIn,
                dec!(900),
                None,
                None,
                Some(dec!(1000))
            )
            .is_err()
        );
    }

    #[test]
    fn deductions_reject_positive_delta() {
        assert!(
            compute_new_weight(
                WeightEventKind::Print,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_err()
        );
        assert!(
            compute_new_weight(
                WeightEventKind::QuickAdjust,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_err()
        );
        assert!(
            compute_new_weight(
                WeightEventKind::Correction,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn status_transitions() {
        assert_eq!(
            next_status(SpoolStatus::Sealed, dec!(990), dec!(-10)),
            SpoolStatus::Active
        );
        assert_eq!(
            next_status(SpoolStatus::Active, dec!(0), dec!(-5)),
            SpoolStatus::Empty
        );
        assert_eq!(
            next_status(SpoolStatus::Empty, dec!(40), dec!(40)),
            SpoolStatus::Active
        );
        assert_eq!(
            next_status(SpoolStatus::Drying, dec!(500), dec!(-10)),
            SpoolStatus::Drying
        );
    }
}
