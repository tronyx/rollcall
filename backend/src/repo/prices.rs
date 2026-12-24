//! What you paid for a filament before: a kilo's price from each purchase
//! of it among your own spools, to tell when a reorder is a good deal.
//!
//! Only spools you own count, empty and archived ones too, and not ones
//! priced 0 or given to you. A spool someone
//! shares with you is theirs, and so is what they paid for it. Currencies
//! are kept apart and never converted.

use super::filaments;
use crate::{
    db::{Db, Dec, q},
    error::AppResult,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

/// One purchase's price: a spool, or an entry of several bought together,
/// with any rolls since taken out of it into entries of their own.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PricePoint {
    /// The entry added first, to link to.
    pub spool_id: Uuid,
    /// Every spool entry of the purchase, `spool_id` first.
    pub spool_ids: Vec<Uuid>,
    /// The purchase date, or the day the spool was added when it has none.
    pub date: NaiveDate,
    /// No purchase date: `date` is the day the spool was added.
    pub undated: bool,
    pub currency: String,
    /// What a kilo cost: what was paid over the kilos bought.
    pub price_per_kg: Decimal,
    /// What the whole purchase cost, all its rolls together.
    pub price_paid: Decimal,
    /// Rolls in the purchase.
    pub spool_count: u32,
    /// Net weight of the whole purchase, all its rolls together.
    pub weight_g: Decimal,
    pub discounted: bool,
    pub discount_note: Option<String>,
    /// Where it came from.
    pub vendor: Option<String>,
    /// The lowest price per kilo paid in its currency (ties are all marked).
    pub lowest: bool,
}

/// The prices paid in one currency.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CurrencyPrices {
    pub currency: String,
    /// Lowest price per kilo.
    pub lowest: Decimal,
    /// Everything paid over every kilo bought, so a big purchase counts for
    /// more than a small one.
    pub average: Decimal,
    /// The newest purchase's price per kilo.
    pub latest: Decimal,
    /// Purchases priced in it.
    pub count: usize,
}

/// `GET /api/filaments/{id}/prices`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FilamentPrices {
    /// Newest first.
    pub points: Vec<PricePoint>,
    /// By currency code.
    pub currencies: Vec<CurrencyPrices>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    #[sqlx(try_from = "Dec")]
    purchase_price: Decimal,
    currency: String,
    purchase_date: Option<NaiveDate>,
    created_at: DateTime<Utc>,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    discounted: bool,
    discount_note: Option<String>,
    vendor: Option<String>,
    lot_number: Option<String>,
}

fn money(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// A kilo's price, to the cent: what was paid over the grams bought. None
/// without a weight.
pub fn per_kg(price: Decimal, weight_g: Decimal) -> Option<Decimal> {
    (weight_g > Decimal::ZERO).then(|| money(price / weight_g * Decimal::ONE_THOUSAND))
}

/// Rolls of one purchase taken out of their entry may differ by a cent
/// each, from splitting the price: two rows are one purchase when one
/// roll's price differs by no more than this.
const SAME_PURCHASE: Decimal = Decimal::from_parts(2, 0, 0, false, 2);

/// Spool rows being put together into one purchase.
struct Purchase {
    first: DateTime<Utc>,
    ids: Vec<(DateTime<Utc>, Uuid)>,
    date: NaiveDate,
    undated: bool,
    currency: String,
    paid: Decimal,
    grams: Decimal,
    rolls: u32,
    /// The lightest roll in it, in grams.
    roll_g: Decimal,
    discounted: bool,
    discount_note: Option<String>,
    vendor: Option<String>,
}

impl Purchase {
    fn of(r: Row) -> Self {
        Purchase {
            first: r.created_at,
            ids: vec![(r.created_at, r.id)],
            date: r.purchase_date.unwrap_or(r.created_at.date_naive()),
            undated: r.purchase_date.is_none(),
            currency: r.currency.trim().to_uppercase(),
            paid: r.purchase_price,
            grams: r.initial_weight_g,
            rolls: r.spool_count.max(1),
            roll_g: r.initial_weight_g / Decimal::from(r.spool_count.max(1)),
            discounted: r.discounted,
            discount_note: r.discount_note,
            vendor: r.vendor,
        }
    }

    /// Price per gram, unrounded.
    fn per_g(&self) -> Decimal {
        self.paid / self.grams
    }

    /// Whether `other`, with the same date, currency, shop, discount and
    /// lot, is a roll of this purchase: about the same price for a roll.
    fn same_price(&self, other: &Purchase) -> bool {
        let roll = self.roll_g.min(other.roll_g);
        (self.per_g() - other.per_g()).abs() * roll <= SAME_PURCHASE
    }

    fn take(&mut self, other: Purchase) {
        self.first = self.first.min(other.first);
        self.ids.extend(other.ids);
        self.undated &= other.undated;
        self.paid += other.paid;
        self.grams += other.grams;
        self.rolls += other.rolls;
        self.roll_g = self.roll_g.min(other.roll_g);
    }
}

/// The prices you paid for filament `id`. Not found when you can't see it.
/// Spools priced 0 and gifts are left out: nothing was paid for them.
pub async fn for_filament(pool: &Db, me: Uuid, id: Uuid) -> AppResult<FilamentPrices> {
    filaments::access(pool, me, id).await?;
    let rows: Vec<Row> = pool
        .all(
            q(
                "SELECT id, purchase_price, currency, purchase_date, created_at, \
                      initial_weight_g, spool_count, discounted, discount_note, vendor, \
                      lot_number \
               FROM spools \
               WHERE filament_id = $1 AND owner_id = $2 \
                 AND purchase_price > 0 AND initial_weight_g > 0 \
                 AND acquisition <> 'gift'",
            )
            .bind(id)
            .bind(me),
        )
        .await?;

    // Rows of one purchase: an entry and the rolls taken out of it, which
    // keep its date, shop, discount, lot and (to about a cent) its price.
    type Key = (
        String,
        NaiveDate,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
    );
    let mut by_key: BTreeMap<Key, Vec<Purchase>> = BTreeMap::new();
    for r in rows {
        let lot = r.lot_number.clone();
        let p = Purchase::of(r);
        let key = (
            p.currency.clone(),
            p.date,
            p.vendor.clone(),
            p.discounted,
            p.discount_note.clone(),
            lot,
        );
        by_key.entry(key).or_default().push(p);
    }
    let mut purchases: Vec<Purchase> = Vec::new();
    for (_, mut rows) in by_key {
        rows.sort_by(|a, b| a.per_g().cmp(&b.per_g()).then(a.first.cmp(&b.first)));
        let mut current: Option<Purchase> = None;
        for p in rows {
            match current.as_mut() {
                Some(c) if c.same_price(&p) => c.take(p),
                _ => purchases.extend(current.replace(p)),
            }
        }
        purchases.extend(current);
    }
    purchases.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then(b.first.cmp(&a.first))
            .then(b.ids[0].1.cmp(&a.ids[0].1))
    });
    let mut points: Vec<PricePoint> = purchases
        .into_iter()
        .filter_map(|mut p| {
            let price_per_kg = per_kg(p.paid, p.grams)?;
            p.ids.sort();
            let spool_ids: Vec<Uuid> = p.ids.into_iter().map(|(_, id)| id).collect();
            Some(PricePoint {
                spool_id: spool_ids[0],
                spool_ids,
                date: p.date,
                undated: p.undated,
                currency: p.currency,
                price_per_kg,
                price_paid: p.paid,
                spool_count: p.rolls,
                weight_g: p.grams,
                discounted: p.discounted,
                discount_note: p.discount_note,
                vendor: p.vendor,
                lowest: false,
            })
        })
        .collect();

    // Newest first, so the first one seen in a currency is its latest.
    struct Sums {
        lowest: Decimal,
        latest: Decimal,
        paid: Decimal,
        grams: Decimal,
        count: usize,
    }
    let mut by: BTreeMap<String, Sums> = BTreeMap::new();
    for p in &points {
        let s = by.entry(p.currency.clone()).or_insert(Sums {
            lowest: p.price_per_kg,
            latest: p.price_per_kg,
            paid: Decimal::ZERO,
            grams: Decimal::ZERO,
            count: 0,
        });
        s.lowest = s.lowest.min(p.price_per_kg);
        s.paid += p.price_paid;
        s.grams += p.weight_g;
        s.count += 1;
    }
    for p in &mut points {
        p.lowest = by[&p.currency].lowest == p.price_per_kg;
    }
    let currencies = by
        .into_iter()
        .map(|(currency, s)| CurrencyPrices {
            currency,
            lowest: s.lowest,
            average: money(s.paid / s.grams * Decimal::ONE_THOUSAND),
            latest: s.latest,
            count: s.count,
        })
        .collect();
    Ok(FilamentPrices { points, currencies })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn a_kilo_is_what_was_paid_over_the_kilos_bought() {
        assert_eq!(per_kg(dec!(25), dec!(1000)), Some(dec!(25)));
        assert_eq!(per_kg(dec!(40), dec!(2000)), Some(dec!(20)));
        assert_eq!(per_kg(dec!(15), dec!(500)), Some(dec!(30)));
        // Three rolls of 333.33 g for 10.00: no drift from a rounded roll.
        assert_eq!(per_kg(dec!(10), dec!(999.99)), Some(dec!(10)));
        assert_eq!(per_kg(dec!(10), dec!(0)), None);
    }
}
