//! Several spools in one entry: how many are left, finding and merging
//! duplicates, and taking one spool out.

use super::{access, get_spool, get_spools, log_event, require_edit};
use crate::repo::rates::BASE;
use crate::{
    db::{Db, Dec, OptDec, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{Access, MAX_SPOOL_COUNT, SpoolStatus, SpoolView, WeightEventKind},
};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(super) fn check_spool_count(n: u32) -> AppResult<()> {
    if (1..=MAX_SPOOL_COUNT).contains(&n) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "spool_count must be between 1 and {MAX_SPOOL_COUNT}"
        )))
    }
}

/// One spool's net weight, out of an entry's total.
pub fn per_spool(total: Decimal, count: u32) -> Decimal {
    (total / Decimal::from(count.max(1))).round_dp(2)
}

/// Spools not used up yet, counting a started one, out of `count` spools of
/// `per_spool` grams each.
pub fn spools_left(remaining: Decimal, per_spool: Decimal, count: u32) -> u32 {
    if remaining <= Decimal::ZERO || per_spool <= Decimal::ZERO {
        return 0;
    }
    (remaining / per_spool)
        .ceil()
        .to_u32()
        .unwrap_or(u32::MAX)
        .clamp(1, count.max(1))
}

/// What the spools besides the one in use hold: full ones, untouched.
pub fn unopened_weight(remaining: Decimal, per_spool: Decimal, count: u32) -> Decimal {
    let others = spools_left(remaining, per_spool, count).saturating_sub(1);
    per_spool * Decimal::from(others)
}

/// Your other sealed entries of the same filament, kind (spool or refill)
/// and spool size: candidates to merge into this one, when it's sealed too.
/// An open spool is tracked by itself, so it's never offered.
pub async fn duplicates(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<SpoolView>> {
    let this = get_spool(pool, me, id).await?;
    if this.access != Access::Owner.as_str() || this.status != SpoolStatus::Sealed {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = pool
        .column(
            q(r#"
        SELECT id FROM spools
        WHERE owner_id = $1 AND filament_id = $2 AND id <> $3
          AND is_refill = $4 AND status = 'sealed'
        ORDER BY created_at, id
        "#)
            .bind(me)
            .bind(this.filament_id)
            .bind(id)
            .bind(this.is_refill),
        )
        .await?;
    Ok(get_spools(pool, me, &ids)
        .await?
        .into_iter()
        .filter(|s| (s.spool_weight_g - this.spool_weight_g).abs() <= Decimal::ONE)
        .collect())
}

#[derive(sqlx::FromRow)]
struct MergeRow {
    owner_id: Uuid,
    filament_id: Uuid,
    is_refill: bool,
    status: SpoolStatus,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
    currency: String,
    label_code: Option<String>,
    lot_number: Option<String>,
    notes: Option<String>,
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
}

const MERGE_COLUMNS: &str = "owner_id, filament_id, is_refill, status, initial_weight_g, \
    remaining_weight_g, spool_count, purchase_price, currency, label_code, lot_number, notes, \
    opened_at";

/// How far along a spool is, to keep the furthest status when merging.
fn status_rank(s: SpoolStatus) -> u8 {
    match s {
        SpoolStatus::Drying => 4,
        SpoolStatus::Active => 3,
        SpoolStatus::Sealed => 2,
        SpoolStatus::Empty => 1,
        SpoolStatus::Archived => 0,
    }
}

/// Folds other entries of the same filament into `id`: their spools,
/// weights and prices add up (a spool with no price counts at the priced
/// ones' average per gram), and their photos, humidity readings, custom
/// values it lacks, and prints move over. Prices in more than one currency
/// are converted to `id`'s at today's exchange rates, and the history says
/// so; without a rate the merge is refused. Their own weight history is
/// summed into one logged correction, and the entries are deleted. Only
/// the owner can merge.
pub async fn merge_spools(pool: &Db, me: Uuid, id: Uuid, from: &[Uuid]) -> AppResult<SpoolView> {
    if from.is_empty() {
        return Err(AppError::BadRequest(
            "pick at least one spool to merge in".into(),
        ));
    }
    if from.contains(&id) {
        return Err(AppError::BadRequest(
            "a spool can't be merged into itself".into(),
        ));
    }
    for s in std::iter::once(&id).chain(from) {
        if access(pool, me, *s).await?.0 != Access::Owner {
            return Err(AppError::Forbidden(
                "Only the spools' owner can merge them.".into(),
            ));
        }
    }

    let rates = crate::repo::rates::load(pool).await?;
    let mut tx = pool.begin().await?;
    let at = now();
    let load = |sid: Uuid| q(format!("SELECT {MERGE_COLUMNS} FROM spools WHERE id = $1")).bind(sid);
    // Writing the row first locks it until the transaction ends.
    tx.run(
        q("UPDATE spools SET updated_at = $2 WHERE id = $1")
            .bind(id)
            .bind(at),
    )
    .await?;
    // A session left running on an entry that isn't drying (from before a
    // status change ended its session at once) is over first.
    for sid in std::iter::once(&id).chain(from) {
        crate::repo::drying::end_left(&mut tx, *sid, at).await?;
    }
    let mut t: MergeRow = tx.one(load(id)).await?;
    // The grams the prices are for, and each price with its currency.
    let mut priced_g = Decimal::ZERO;
    let mut prices: Vec<(String, Decimal)> = Vec::new();
    if let Some(p) = t.purchase_price {
        priced_g = t.initial_weight_g;
        prices.push((t.currency.trim().to_string(), p));
    }
    let mut merged_in = 0u32;
    let mut added = Decimal::ZERO;
    let mut notes: Vec<String> = t.notes.iter().cloned().collect();

    for &sid in from {
        let s: MergeRow = tx.one(load(sid)).await?;
        if s.owner_id != t.owner_id || s.filament_id != t.filament_id {
            return Err(AppError::BadRequest(
                "only entries of the same filament can be merged".into(),
            ));
        }
        if s.is_refill != t.is_refill {
            return Err(AppError::BadRequest(
                "a spool and a refill can't be merged".into(),
            ));
        }
        let (tp, sp) = (
            per_spool(t.initial_weight_g, t.spool_count),
            per_spool(s.initial_weight_g, s.spool_count),
        );
        if (tp - sp).abs() > Decimal::ONE {
            return Err(AppError::BadRequest(format!(
                "spools of different sizes ({tp} g and {sp} g) can't be merged"
            )));
        }

        if let Some(p) = s.purchase_price {
            prices.push((s.currency.trim().to_string(), p));
            priced_g += s.initial_weight_g;
        }
        t.spool_count += s.spool_count;
        t.initial_weight_g += s.initial_weight_g;
        t.remaining_weight_g += s.remaining_weight_g;
        added += s.remaining_weight_g;
        merged_in += s.spool_count;
        if status_rank(s.status) > status_rank(t.status) {
            t.status = s.status;
        }
        t.opened_at = match (t.opened_at, s.opened_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        t.lot_number = t.lot_number.take().or(s.lot_number);
        if let Some(n) = s.notes
            && !notes.contains(&n)
        {
            notes.push(n);
        }
        // The merged entry's label code moves over when this one has none.
        if t.label_code.is_none() && s.label_code.is_some() {
            tx.run(q("UPDATE spools SET label_code = NULL WHERE id = $1").bind(sid))
                .await?;
            t.label_code = s.label_code;
        }

        // A spool dries in one session at a time: when both entries have
        // one running, the one merged in ends, as `other`.
        let both: bool = tx
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM drying_sessions \
                   WHERE spool_id = $1 AND ended_at IS NULL)")
                .bind(id),
            )
            .await?;
        if both {
            tx.run(
                q(
                    "UPDATE drying_sessions SET ended_at = $2, ended_by = 'other' \
                   WHERE spool_id = $1 AND ended_at IS NULL",
                )
                .bind(sid)
                .bind(at),
            )
            .await?;
        }
        for table in [
            "photos",
            "humidity_readings",
            "print_slots",
            "drying_sessions",
            "spool_tags",
        ] {
            let moved = tx
                .run(
                    q(format!(
                        "UPDATE {table} SET spool_id = $1 WHERE spool_id = $2"
                    ))
                    .bind(id)
                    .bind(sid),
                )
                .await?;
            // Readings moved onto days the daily clean-up has thinned
            // already: it goes through them all again next time.
            if table == "humidity_readings" && moved > 0 {
                crate::repo::retention::forget_thinning(&mut tx).await?;
            }
        }
        tx.run(
            q(r#"
            UPDATE spool_custom_values SET spool_id = $1
            WHERE spool_id = $2
              AND field_id NOT IN (SELECT field_id FROM (
                  SELECT field_id FROM spool_custom_values WHERE spool_id = $1) AS mine)
            "#)
            .bind(id)
            .bind(sid),
        )
        .await?;
        tx.run(q("DELETE FROM spools WHERE id = $1").bind(sid))
            .await?;
    }

    // One currency adds up as it is. More than one is converted to the
    // kept entry's, at today's rates.
    let mut converted: Option<String> = None;
    let currency = match prices.first() {
        None => t.currency.trim().to_string(),
        Some((first, _)) if prices.iter().all(|(c, _)| c == first) => {
            t.purchase_price = Some(prices.iter().map(|(_, p)| *p).sum());
            first.clone()
        }
        Some(_) => {
            let to = t.currency.trim().to_string();
            let mut total = Decimal::ZERO;
            let mut from: BTreeMap<String, Decimal> = BTreeMap::new();
            for (c, p) in &prices {
                let Some(v) = rates.convert(*p, c, &to) else {
                    let missing = if rates.convert(Decimal::ONE, BASE, c).is_none() {
                        c
                    } else {
                        &to
                    };
                    return Err(AppError::BadRequest(format!(
                        "spools priced in different currencies can't be merged without an \
                         exchange rate for {missing}; an admin can type one under Settings › \
                         Exchange rates"
                    )));
                };
                total += v;
                if *c != to {
                    *from.entry(c.clone()).or_default() += *p;
                }
            }
            let date = from
                .keys()
                .filter_map(|c| rates.date(c, &to))
                .min()
                .map(|d| format!(" of {d}"))
                .unwrap_or_default();
            let amounts: Vec<String> = from
                .iter()
                .map(|(c, p)| format!("{:.2} {c}", p.round_dp(2)))
                .collect();
            converted = Some(format!(
                "{} converted to {to} at the exchange rates{date}",
                amounts.join(" and ")
            ));
            t.purchase_price = Some(total.round_dp(2));
            to
        }
    };
    // Spools with no price cost what the priced ones do, gram for gram.
    if let Some(price) = t.purchase_price
        && priced_g > Decimal::ZERO
        && priced_g < t.initial_weight_g
    {
        t.purchase_price = Some((price * t.initial_weight_g / priced_g).round_dp(2));
    }
    if t.remaining_weight_g > Decimal::ZERO && t.status == SpoolStatus::Empty {
        t.status = SpoolStatus::Sealed;
    }
    let notes = (!notes.is_empty()).then(|| notes.join("\n\n"));
    tx.run(
        q(r#"
        UPDATE spools SET
            spool_count = $2, initial_weight_g = $3, remaining_weight_g = $4,
            purchase_price = $5, status = $6, opened_at = $7, lot_number = $8,
            notes = $9, label_code = $10, currency = $12,
            emptied_at = CASE WHEN $6 = 'empty' THEN emptied_at END,
            updated_at = $11
        WHERE id = $1
        "#)
        .bind(id)
        .bind(t.spool_count as i32)
        .bind(t.initial_weight_g)
        .bind(t.remaining_weight_g)
        .bind(t.purchase_price)
        .bind(t.status)
        .bind(t.opened_at)
        .bind(t.lot_number)
        .bind(notes)
        .bind(t.label_code)
        .bind(at)
        .bind(currency),
    )
    .await?;
    // Drying with no session running (an entry was drying without one):
    // it starts one.
    crate::repo::drying::start_by_status(&mut tx, id, at).await?;
    log_event(
        &mut tx,
        id,
        WeightEventKind::Correction,
        added,
        t.remaining_weight_g,
        None,
        None,
        Some(format!(
            "Merged in {merged_in} spool{}{}",
            if merged_in == 1 { "" } else { "s" },
            converted.map(|c| format!(". {c}")).unwrap_or_default()
        )),
    )
    .await?;
    tx.commit().await?;
    get_spool(pool, me, id).await
}

#[derive(sqlx::FromRow)]
struct SplitRow {
    status: SpoolStatus,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
}

/// Which spool [`split_off`] takes out of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The one in use, when one is: what's left of it goes with it, and the
    /// rest stay sealed.
    InUse,
    /// A full, unopened one, being opened now: the entry keeps the rest as
    /// they were.
    Unopened,
}

/// How an entry of `count` spools splits: the grams the spool taken out
/// holds, and what the entry keeps. None when fewer than two spools still
/// hold filament.
pub fn split_weights(
    initial: Decimal,
    remaining: Decimal,
    count: u32,
    take: Take,
) -> Option<(Decimal, Decimal)> {
    let each = per_spool(initial, count);
    if count < 2 || spools_left(remaining, each, count) < 2 {
        return None;
    }
    let taken = match take {
        Take::InUse => remaining - unopened_weight(remaining, each, count),
        Take::Unopened => each,
    };
    let taken = taken.min(remaining).max(Decimal::ZERO);
    Some((taken, remaining - taken))
}

/// Takes one spool out of an entry of several into an entry of its own, for
/// the same filament and with the same details, so it can be opened, moved
/// or weighed by itself. The entry's weights, spool count and price go down
/// by that spool's share, and both weight histories say so. Its label code,
/// notes, tags, photos and printer slots stay with the entry; custom values
/// are copied. It keeps the entry's purchase date and the day the entry
/// was added, since it was bought with the rest. Returns the new entry,
/// or None when fewer than two spools of the entry still hold filament.
pub(crate) async fn split_off(
    tx: &mut Tx,
    id: Uuid,
    take: Take,
    status: Option<SpoolStatus>,
) -> AppResult<Option<Uuid>> {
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
    let row: SplitRow = tx
        .one(
            q(
                "SELECT status, initial_weight_g, remaining_weight_g, spool_count, purchase_price \
               FROM spools WHERE id = $1",
            )
            .bind(id),
        )
        .await?;
    let Some((taken, kept)) = split_weights(
        row.initial_weight_g,
        row.remaining_weight_g,
        row.spool_count,
        take,
    ) else {
        return Ok(None);
    };
    let count = row.spool_count;
    let each = per_spool(row.initial_weight_g, count);
    let price = row
        .purchase_price
        .map(|p| (p / Decimal::from(count)).round_dp(2));
    let in_use = matches!(row.status, SpoolStatus::Active | SpoolStatus::Drying);
    // The one taken out: its status, else the entry's when the spool in use
    // goes, else sealed.
    let new_status = status.unwrap_or(match take {
        Take::InUse if in_use => row.status,
        _ => SpoolStatus::Sealed,
    });
    // What the entry keeps is untouched once the spool in use has gone.
    let (kept_status, kept_opened) = if take == Take::InUse && in_use {
        (SpoolStatus::Sealed, false)
    } else {
        (row.status, true)
    };

    let new = new_id();
    tx.run(
        q(r#"
        INSERT INTO spools (
            id, owner_id, filament_id, location_id, status, initial_weight_g,
            remaining_weight_g, tare_weight_g, purchase_price, currency, purchase_date,
            vendor, lot_number, acquisition, discounted, discount_note, opened_at,
            last_dried_at, created_at, updated_at, is_refill, spool_count, last_checked_at
        )
        SELECT $2, owner_id, filament_id, location_id, $3, $4, $5, tare_weight_g, $6,
               currency, purchase_date, vendor, lot_number, acquisition, discounted,
               discount_note,
               CASE WHEN $3 IN ('active', 'drying') THEN coalesce(opened_at, $7) END,
               last_dried_at, created_at, $7, is_refill, 1, last_checked_at
        FROM spools WHERE id = $1
        "#)
        .bind(id)
        .bind(new)
        .bind(new_status)
        .bind(each)
        .bind(taken)
        .bind(price)
        .bind(at),
    )
    .await?;
    tx.run(
        q(r#"
        UPDATE spools SET
            spool_count = $2, initial_weight_g = $3, remaining_weight_g = $4,
            purchase_price = $5, status = $6,
            opened_at = CASE WHEN $7 THEN opened_at END,
            updated_at = $8
        WHERE id = $1
        "#)
        .bind(id)
        .bind((count - 1) as i32)
        .bind(row.initial_weight_g - each)
        .bind(kept)
        .bind(row.purchase_price.zip(price).map(|(p, q)| p - q))
        .bind(kept_status)
        .bind(kept_opened)
        .bind(at),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO spool_custom_values (field_id, spool_id, value)
        SELECT field_id, $2, value FROM spool_custom_values WHERE spool_id = $1
        "#)
        .bind(id)
        .bind(new),
    )
    .await?;
    log_event(
        tx,
        id,
        WeightEventKind::Correction,
        -taken,
        kept,
        None,
        None,
        Some("Took one spool out into its own entry".into()),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO spool_weight_events (spool_id, kind, delta_g, weight_after_g, created_at)
        VALUES ($1, 'initial', $2, $2, $3)
        "#)
        .bind(new)
        .bind(taken)
        .bind(at),
    )
    .await?;
    // The spool taken out drying takes the entry's drying session along,
    // when the entry stops drying; else it starts one of its own.
    if new_status == SpoolStatus::Drying {
        if kept_status != SpoolStatus::Drying {
            tx.run(
                q("UPDATE drying_sessions SET spool_id = $2 \
                   WHERE spool_id = $1 AND ended_at IS NULL")
                .bind(id)
                .bind(new),
            )
            .await?;
        }
        crate::repo::drying::start_by_status(tx, new, at).await?;
    }
    Ok(Some(new))
}

/// "Take one out": splits one spool, the one in use when there is one, out
/// of an entry of several. Returns the new entry.
pub async fn split_spool(pool: &Db, me: Uuid, id: Uuid) -> AppResult<SpoolView> {
    require_edit(pool, me, id).await?;
    let mut tx = pool.begin().await?;
    let Some(new) = split_off(&mut tx, id, Take::InUse, None).await? else {
        return Err(AppError::BadRequest(
            "This entry doesn't have two spools with filament left to split.".into(),
        ));
    };
    tx.commit().await?;
    get_spool(pool, me, new).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn split_weights_take_the_spool_in_use_or_a_sealed_one() {
        use super::{Take, split_weights};
        use rust_decimal::Decimal;
        let d = |n: i64| Decimal::from(n);
        // Four full spools: either way, one full one.
        assert_eq!(
            split_weights(d(4000), d(4000), 4, Take::InUse),
            Some((d(1000), d(3000)))
        );
        // One in use at 600 g: it goes with what's left of it, or a full one.
        assert_eq!(
            split_weights(d(2000), d(1600), 2, Take::InUse),
            Some((d(600), d(1000)))
        );
        assert_eq!(
            split_weights(d(2000), d(1600), 2, Take::Unopened),
            Some((d(1000), d(600)))
        );
        // Only one spool with filament left, or only one spool.
        assert_eq!(split_weights(d(2000), d(900), 2, Take::InUse), None);
        assert_eq!(split_weights(d(1000), d(1000), 1, Take::InUse), None);
    }

    #[test]
    fn counts_spools_left() {
        assert_eq!(spools_left(dec!(2000), dec!(1000), 2), 2);
        assert_eq!(spools_left(dec!(1700), dec!(1000), 2), 2);
        assert_eq!(spools_left(dec!(1000), dec!(1000), 2), 1);
        assert_eq!(spools_left(dec!(0.5), dec!(1000), 2), 1);
        assert_eq!(spools_left(dec!(0), dec!(1000), 2), 0);
        // A little overfill doesn't count as another spool.
        assert_eq!(spools_left(dec!(1050), dec!(1000), 1), 1);
        assert_eq!(unopened_weight(dec!(1700), dec!(1000), 2), dec!(1000));
        assert_eq!(unopened_weight(dec!(700), dec!(1000), 2), dec!(0));
    }
}
