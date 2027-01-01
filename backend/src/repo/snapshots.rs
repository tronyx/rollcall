//! History that stays as it was. When filament leaves a spool, what it was
//! and what it cost is written down with the print (or, for a weigh-in or a
//! quick deduct, in `other_use`), and a print's electricity is priced when
//! it is logged. Deleting the spool, or changing a price, the electricity
//! rate or a printer's watts afterwards, changes none of it.
//!
//! One rule for what was never written down: a missing value is filled in
//! from today's the first time it can be, and from then on it stays. That
//! covers prints logged before Rollcall kept these values, a restored older
//! backup, and a price or rate that is only entered later.

use crate::{
    db::{Db, Dec, OptDec, Tx, insert_ignore, new_id, q},
    error::AppResult,
    models::{WeightEvent, WeightEventKind},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Costs are kept to this many places and only rounded when shown, so a
/// total of many small amounts isn't off by their rounding.
const COST_DP: u32 = 6;

/// What `grams` cost, from a spool's price for its whole weight. None
/// without a price.
pub(crate) fn cost_of(
    grams: Decimal,
    price: Option<Decimal>,
    weight: Option<Decimal>,
) -> Option<Decimal> {
    match (price, weight) {
        (Some(p), Some(w)) if w > Decimal::ZERO => Some((p * grams / w).round_dp(COST_DP)),
        _ => None,
    }
}

/// A spool's filament and price as they are now.
#[derive(sqlx::FromRow)]
struct SpoolNow {
    owner_id: Uuid,
    filament_id: Uuid,
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    currency: String,
    brand_name: String,
    material_code: String,
    color_name: String,
    color_hex: Option<String>,
}

const SPOOL_NOW: &str = r#"
    SELECT s.owner_id, s.filament_id, s.purchase_price, s.initial_weight_g, s.currency,
           b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex
    FROM spools s
    JOIN filaments f ON f.id = s.filament_id
    JOIN brands b    ON b.id = f.brand_id
    JOIN materials m ON m.id = f.material_id
"#;

/// The columns of `print_slots` that say what the filament was, emptied:
/// for a slot that goes back to waiting.
pub(crate) const CLEAR_SLOT: &str = "filament_id = NULL, brand_name = NULL, \
    material_code = NULL, color_name = NULL, spool_color_hex = NULL, cost = NULL, currency = NULL";

/// Writes down what a slot's filament is and costs as it is taken from
/// `spool_id`, with the weight event that took it. Inside the transaction
/// that takes it.
pub(crate) async fn slot_taken(
    tx: &mut Tx,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
    grams: Decimal,
    event_id: i64,
) -> AppResult<()> {
    let now: SpoolNow = tx
        .one(q(format!("{SPOOL_NOW} WHERE s.id = $1")).bind(spool_id))
        .await?;
    tx.run(
        q(r#"
        UPDATE print_slots
        SET weight_event_id = $3, filament_id = $4, brand_name = $5, material_code = $6,
            color_name = $7, spool_color_hex = $8, cost = $9, currency = $10
        WHERE print_id = $1 AND slot = $2
        "#)
        .bind(print_id)
        .bind(slot)
        .bind(event_id)
        .bind(now.filament_id)
        .bind(now.brand_name)
        .bind(now.material_code)
        .bind(now.color_name)
        .bind(now.color_hex)
        .bind(cost_of(
            grams,
            now.purchase_price,
            Some(now.initial_weight_g),
        ))
        .bind(now.currency.trim()),
    )
    .await?;
    Ok(())
}

/// What a slot's filament was and cost when it was taken: see [`slot_taken`].
#[derive(sqlx::FromRow)]
pub(crate) struct Kept {
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    filament_id: Option<Uuid>,
    brand_name: Option<String>,
    material_code: Option<String>,
    color_name: Option<String>,
    spool_color_hex: Option<String>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
    currency: Option<String>,
}

/// A slot's [`Kept`], if it was written down.
pub(crate) async fn kept(tx: &mut Tx, print_id: Uuid, slot: i16) -> AppResult<Option<Kept>> {
    let kept: Option<Kept> = tx
        .opt(
            q(
                "SELECT grams, filament_id, brand_name, material_code, color_name, \
                      spool_color_hex, cost, currency \
               FROM print_slots WHERE print_id = $1 AND slot = $2",
            )
            .bind(print_id)
            .bind(slot),
        )
        .await?;
    Ok(kept.filter(|k| k.brand_name.is_some()))
}

/// Has a slot that was just taken from `spool_id` again, with other grams,
/// keep what its filament was and cost the first time: the cost goes with
/// the grams. A spool whose price hasn't changed is left with the cost
/// [`slot_taken`] worked out, which is exact.
pub(crate) async fn keep(
    tx: &mut Tx,
    print_id: Uuid,
    slot: i16,
    spool_id: Uuid,
    grams: Decimal,
    kept: &Kept,
) -> AppResult<()> {
    let now: SpoolNow = tx
        .one(q(format!("{SPOOL_NOW} WHERE s.id = $1")).bind(spool_id))
        .await?;
    let first = kept.grams.filter(|g| *g > Decimal::ZERO);
    let priced = |g: Decimal| cost_of(g, now.purchase_price, Some(now.initial_weight_g));
    let currency = now.currency.trim();
    let same_price = first.and_then(priced) == kept.cost
        && kept
            .currency
            .as_deref()
            .is_none_or(|c| c.trim() == currency);
    let (cost, currency) = match (kept.cost, first) {
        (Some(cost), Some(first)) if !same_price => (
            Some((cost * grams / first).round_dp(COST_DP)),
            kept.currency.as_deref().unwrap_or(currency),
        ),
        _ => (priced(grams), currency),
    };
    tx.run(
        q(r#"
        UPDATE print_slots
        SET filament_id = $3, brand_name = $4, material_code = $5, color_name = $6,
            spool_color_hex = $7, cost = $8, currency = $9
        WHERE print_id = $1 AND slot = $2
        "#)
        .bind(print_id)
        .bind(slot)
        .bind(kept.filament_id)
        .bind(&kept.brand_name)
        .bind(&kept.material_code)
        .bind(&kept.color_name)
        .bind(&kept.spool_color_hex)
        .bind(cost)
        .bind(currency),
    )
    .await?;
    Ok(())
}

/// Counts a change in a spool's weight that no print explains (a weigh-in,
/// a quick deduct, "set remaining", an undo of one of those) as filament
/// used some other way. Inside the transaction that changed the weight.
/// What a print took, or gave back, is on the print and never comes here.
pub(crate) async fn other_use(tx: &mut Tx, event: &WeightEvent) -> AppResult<()> {
    let kind = match event.kind {
        WeightEventKind::QuickAdjust => "quick_adjust",
        WeightEventKind::WeighIn => "weigh_in",
        WeightEventKind::Correction => "correction",
        WeightEventKind::Print | WeightEventKind::Initial => return Ok(()),
    };
    if event.delta_g.is_zero() {
        return Ok(());
    }
    let now: SpoolNow = tx
        .one(q(format!("{SPOOL_NOW} WHERE s.id = $1")).bind(event.spool_id))
        .await?;
    let sql = insert_other_use(tx.backend());
    tx.run(bind_other_use(
        q(sql),
        &now,
        event.spool_id,
        event.id,
        kind,
        event.delta_g,
        event.created_at,
    ))
    .await?;
    Ok(())
}

fn insert_other_use(backend: crate::db::Backend) -> String {
    insert_ignore(
        backend,
        "INSERT INTO other_use (id, owner_id, spool_id, weight_event_id, filament_id, kind, \
         grams, cost, currency, brand_name, material_code, color_name, color_hex, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
}

fn bind_other_use(
    query: crate::db::Query,
    now: &SpoolNow,
    spool_id: Uuid,
    event_id: i64,
    kind: &str,
    delta_g: Decimal,
    at: DateTime<Utc>,
) -> crate::db::Query {
    // What left the spool is the weight it lost.
    let grams = -delta_g;
    query
        .bind(new_id())
        .bind(now.owner_id)
        .bind(spool_id)
        .bind(event_id)
        .bind(now.filament_id)
        .bind(kind)
        .bind(grams)
        .bind(cost_of(
            grams,
            now.purchase_price,
            Some(now.initial_weight_g),
        ))
        .bind(now.currency.trim())
        .bind(&now.brand_name)
        .bind(&now.material_code)
        .bind(&now.color_name)
        .bind(&now.color_hex)
        .bind(at)
}

#[derive(sqlx::FromRow)]
struct SlotToFill {
    print_id: Uuid,
    slot: i16,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
    slot_brand: Option<String>,
    #[sqlx(flatten)]
    now: SpoolNow,
}

/// Fills in, for logged slots whose spool is still there, what was never
/// written down: what the filament is, and its cost once the spool has a
/// price. With `spool`, only that spool's slots. Returns how many it filled.
pub async fn fill_slots(pool: &Db, spool: Option<Uuid>) -> AppResult<u64> {
    let rows: Vec<SlotToFill> = pool
        .all(
            q(r#"
        SELECT ps.print_id, ps.slot, ps.grams, ps.brand_name AS slot_brand,
               s.owner_id, s.filament_id, s.purchase_price, s.initial_weight_g, s.currency,
               b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex
        FROM print_slots ps
        JOIN spools s    ON s.id = ps.spool_id
        JOIN filaments f ON f.id = s.filament_id
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE ps.status = 'logged' AND ps.grams IS NOT NULL
          AND (ps.brand_name IS NULL OR (ps.cost IS NULL AND s.purchase_price IS NOT NULL))
          AND ($1 IS NULL OR ps.spool_id = $1)
        "#)
            .bind(spool),
        )
        .await?;
    let mut filled = 0;
    for r in rows {
        // What the filament was is only written where nothing is: a slot
        // that has it keeps it, and only gains its cost.
        let fresh = r.slot_brand.is_none();
        let cost = cost_of(r.grams, r.now.purchase_price, Some(r.now.initial_weight_g));
        filled += pool
            .run(
                q(r#"
            UPDATE print_slots
            SET filament_id = coalesce(filament_id, $3), brand_name = coalesce(brand_name, $4),
                material_code = coalesce(material_code, $5),
                color_name = coalesce(color_name, $6),
                spool_color_hex = coalesce(spool_color_hex, $7),
                cost = coalesce(cost, $8), currency = coalesce(currency, $9)
            WHERE print_id = $1 AND slot = $2 AND status = 'logged'
            "#)
                .bind(r.print_id)
                .bind(r.slot)
                .bind(fresh.then_some(r.now.filament_id))
                .bind(fresh.then_some(r.now.brand_name))
                .bind(fresh.then_some(r.now.material_code))
                .bind(fresh.then_some(r.now.color_name))
                .bind(if fresh { r.now.color_hex } else { None })
                .bind(cost)
                .bind(r.now.currency.trim()),
            )
            .await?;
    }
    Ok(filled)
}

/// Which prints [`fill_power`] looks at.
#[derive(Debug, Clone, Copy)]
pub enum Prints {
    /// Every account's: at startup and after a restore.
    All,
    /// One account's: its rate or a printer's watts changed.
    Of(Uuid),
    /// One print: it was just logged, or its time changed.
    One(Uuid),
}

#[derive(sqlx::FromRow)]
struct PowerToFill {
    id: Uuid,
    duration_s: i32,
    power_w: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    power_rate: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    power_wh: Option<Decimal>,
    printer_w: Option<i32>,
    default_w: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    electricity_rate: Option<Decimal>,
    default_currency: String,
}

/// The energy `seconds` at `watts` take, in Wh.
pub(crate) fn energy_wh(seconds: i32, watts: i32) -> Decimal {
    (Decimal::from(seconds) * Decimal::from(watts) / Decimal::from(3600)).round_dp(3)
}

/// What `wh` cost at `rate` per kWh, unrounded.
pub(crate) fn power_cost(wh: Decimal, rate: Decimal) -> Decimal {
    (wh / Decimal::ONE_THOUSAND * rate).round_dp(COST_DP)
}

/// Prices the electricity of prints that have a time and no cost yet: at
/// the watts and rate already written on the print, else the printer's
/// watts (or the default printer's) and the account's rate as they are now.
/// A print it can't price yet (no rate, or no watts) keeps what is known
/// and is tried again the next time. Returns how many prints it changed.
pub async fn fill_power(pool: &Db, which: Prints) -> AppResult<u64> {
    let (owner, print) = match which {
        Prints::All => (None, None),
        Prints::Of(owner) => (Some(owner), None),
        Prints::One(print) => (None, Some(print)),
    };
    let rows: Vec<PowerToFill> = pool
        .all(
            q(r#"
        SELECT p.id, p.duration_s, p.power_w, p.power_rate, p.power_wh,
               pr.power_w AS printer_w,
               (SELECT d.power_w FROM printers d
                WHERE d.owner_id = p.owner_id AND d.is_default
                ORDER BY d.id LIMIT 1) AS default_w,
               us.electricity_rate, us.default_currency
        FROM prints p
        JOIN user_settings us ON us.user_id = p.owner_id
        LEFT JOIN printers pr ON pr.id = p.printer_id
        WHERE p.duration_s IS NOT NULL AND NOT p.awaiting_print AND p.power_cost IS NULL
          AND ($1 IS NULL OR p.owner_id = $1)
          AND ($2 IS NULL OR p.id = $2)
        "#)
            .bind(owner)
            .bind(print),
        )
        .await?;
    let mut filled = 0;
    for r in rows {
        let watts = r.power_w.or(r.printer_w).or(r.default_w);
        let rate = r.power_rate.or(r.electricity_rate);
        let wh = watts.map(|w| energy_wh(r.duration_s, w));
        let cost = wh.zip(rate).map(|(wh, rate)| power_cost(wh, rate));
        if watts == r.power_w && rate == r.power_rate && wh == r.power_wh && cost.is_none() {
            // Nothing more is known than last time.
            continue;
        }
        filled += pool
            .run(
                q(r#"
            UPDATE prints
            SET power_w = $2, power_rate = $3, power_wh = $4, power_cost = $5,
                power_currency = $6
            WHERE id = $1 AND power_cost IS NULL
            "#)
                .bind(r.id)
                .bind(watts)
                .bind(rate)
                .bind(wh)
                .bind(cost)
                .bind(cost.map(|_| r.default_currency.trim().to_string())),
            )
            .await?;
    }
    Ok(filled)
}

/// A print's time changed: its energy and cost are worked out again, at
/// the watts and rate it was priced at (or today's, if it never was).
pub async fn reprice_power(pool: &Db, print_id: Uuid) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE prints SET power_wh = NULL, power_cost = NULL, power_currency = NULL \
           WHERE id = $1",
        )
        .bind(print_id),
    )
    .await?;
    fill_power(pool, Prints::One(print_id)).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct EventToCount {
    event_id: i64,
    spool_id: Uuid,
    kind: String,
    #[sqlx(try_from = "Dec")]
    delta_g: Decimal,
    created_at: DateTime<Utc>,
    #[sqlx(flatten)]
    now: SpoolNow,
}

/// Counts the weight changes from before Rollcall kept `other_use` (or from
/// a restored older backup): every weigh-in, quick deduct and correction
/// in the weight history that isn't counted yet. Corrections that only
/// moved filament between entries, or gave a print's back, are told by the
/// note Rollcall wrote on them. Returns how many it added.
pub async fn fill_other_use(pool: &Db) -> AppResult<u64> {
    let rows: Vec<EventToCount> = pool
        .all(q(r#"
        SELECT e.id AS event_id, e.spool_id, e.kind, e.delta_g, e.created_at,
               s.owner_id, s.filament_id, s.purchase_price, s.initial_weight_g, s.currency,
               b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex
        FROM spool_weight_events e
        JOIN spools s    ON s.id = e.spool_id
        JOIN filaments f ON f.id = s.filament_id
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE e.delta_g <> 0
          AND (e.kind IN ('quick_adjust', 'weigh_in')
               OR (e.kind = 'correction'
                   AND (e.note IS NULL
                        OR (e.note NOT LIKE 'Undo print:%'
                            AND e.note NOT LIKE 'Merged in %'
                            AND e.note NOT LIKE 'Took one spool out%'
                            AND e.note NOT LIKE 'Spools: %'
                            AND e.note NOT LIKE 'Cut down to%'))))
          AND NOT EXISTS (SELECT 1 FROM other_use o
                          WHERE o.spool_id = e.spool_id AND o.weight_event_id = e.id)
        ORDER BY e.id
        "#))
        .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let sql = insert_other_use(tx.backend());
    let mut added = 0;
    for r in rows {
        added += tx
            .run(bind_other_use(
                q(sql.clone()),
                &r.now,
                r.spool_id,
                r.event_id,
                &r.kind,
                r.delta_g,
                r.created_at,
            ))
            .await?;
    }
    tx.commit().await?;
    Ok(added)
}

/// Fills in everything that was never written down, from today's values:
/// run at startup and after a restore. Running it again changes nothing.
pub async fn backfill(pool: &Db) -> AppResult<()> {
    let slots = fill_slots(pool, None).await?;
    let prints = fill_power(pool, Prints::All).await?;
    let other = fill_other_use(pool).await?;
    if slots + prints + other > 0 {
        tracing::info!(
            slots,
            prints,
            other_use = other,
            "recorded costs and usage for history that had none"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn slot_cost() {
        assert_eq!(
            cost_of(dec!(50), Some(dec!(20)), Some(dec!(1000))),
            Some(dec!(1))
        );
        assert_eq!(cost_of(dec!(50), None, Some(dec!(1000))), None);
        assert_eq!(cost_of(dec!(50), Some(dec!(20)), Some(dec!(0))), None);
        // Kept past the cent, so many small amounts add up right.
        assert_eq!(
            cost_of(dec!(1), Some(dec!(19.99)), Some(dec!(1000))),
            Some(dec!(0.01999))
        );
    }

    #[test]
    fn prices_a_print() {
        // 2 h at 300 W = 600 Wh = 0.6 kWh, at 0.30 = 0.18.
        let wh = energy_wh(7200, 300);
        assert_eq!(wh, dec!(600));
        assert_eq!(power_cost(wh, dec!(0.30)), dec!(0.18));
        // 5 minutes at 95 W: under a cent, and kept.
        let wh = energy_wh(300, 95);
        assert_eq!(wh, dec!(7.917));
        assert_eq!(power_cost(wh, dec!(0.30)), dec!(0.002375));
    }
}
