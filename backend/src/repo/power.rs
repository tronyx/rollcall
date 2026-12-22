//! What prints cost in electricity. Each print is priced once, when it is
//! logged: how long it ran, at the watts its printer drew then (or the
//! default printer's, for a print from the slicer) and what a kWh cost in
//! Settings then (see [`super::snapshots`]). The totals here add those
//! kept amounts up, so changing the rate or a printer's watts later changes
//! no past print.

use crate::{
    db::{Db, Dec, OptDec, q},
    error::AppResult,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// The currency an account's electricity is priced in now.
pub async fn currency(pool: &Db, me: Uuid) -> AppResult<String> {
    let c: Option<String> = pool
        .scalar_opt(q("SELECT default_currency FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(c.map_or_else(|| "USD".into(), |c| c.trim().to_string()))
}

/// Time and electricity of a set of prints.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Power {
    /// Seconds printed, of the prints with a known time.
    pub seconds: i64,
    /// What that cost, by the currency each print was priced in. Not
    /// rounded: round the total, not the parts.
    pub costs: BTreeMap<String, Decimal>,
}

impl Power {
    pub fn hours(&self) -> Decimal {
        (Decimal::from(self.seconds) / Decimal::from(3600)).round_dp(1)
    }

    /// The cost to show, to the cent, with its currency: the amount in
    /// `preferred` (the account's currency now) when there is one, else the
    /// largest. Prints are only ever in more than one currency if the
    /// account changed its currency along the way.
    pub fn cost(&self, preferred: &str) -> Option<(Decimal, String)> {
        let (currency, amount) = self.costs.get_key_value(preferred).or_else(|| {
            self.costs
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        })?;
        Some((amount.round_dp(2), currency.clone()))
    }
}

#[derive(sqlx::FromRow)]
struct PowerRow {
    project_id: Option<Uuid>,
    power_currency: Option<String>,
    #[sqlx(try_from = "Dec")]
    seconds: Decimal,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
}

/// Your prints' time and electricity by project (`None` for prints in no
/// project), since `since`; with `project`, only that project's. Added up
/// in the database.
pub async fn by_project(
    pool: &Db,
    me: Uuid,
    since: Option<DateTime<Utc>>,
    project: Option<Uuid>,
) -> AppResult<HashMap<Option<Uuid>, Power>> {
    let rows: Vec<PowerRow> = pool
        .all(
            q(format!(
                r#"
        SELECT p.project_id, p.power_currency, sum(p.duration_s) AS seconds,
               sum(p.power_cost) AS cost
        FROM prints p
        WHERE p.owner_id = $1 AND p.duration_s IS NOT NULL AND NOT p.awaiting_print
          AND ($2 IS NULL OR {PRINTED_AT} >= $2)
          AND ($3 IS NULL OR p.project_id = $3)
        GROUP BY p.project_id, p.power_currency
        "#,
                PRINTED_AT = super::prints::PRINTED_AT
            ))
            .bind(me)
            .bind(since)
            .bind(project),
        )
        .await?;
    let mut out: HashMap<Option<Uuid>, Power> = HashMap::new();
    for r in rows {
        let p = out.entry(r.project_id).or_default();
        p.seconds += i64::try_from(r.seconds.trunc()).unwrap_or(i64::MAX);
        if let (Some(cost), Some(currency)) = (r.cost, r.power_currency) {
            *p.costs.entry(currency.trim().to_string()).or_default() += cost;
        }
    }
    Ok(out)
}

/// What one printer's prints used in electricity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrinterPower {
    /// Watt-hours, or `None` when none of its prints knew the watts.
    pub wh: Option<Decimal>,
    /// What that cost, by the currency each print was priced in. Not rounded.
    pub costs: BTreeMap<String, Decimal>,
}

impl PrinterPower {
    /// The costs as a [`Power`], to pick the one to show with [`Power::cost`].
    pub fn power(&self) -> Power {
        Power {
            seconds: 0,
            costs: self.costs.clone(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct PrinterRow {
    printer_id: Option<Uuid>,
    power_currency: Option<String>,
    #[sqlx(try_from = "OptDec")]
    wh: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
}

/// Your printers' electricity, since `since` (`None` for prints with no
/// printer, from the slicer): every print, failed ones too, as they all used it. Added up in the database.
pub async fn by_printer(
    pool: &Db,
    me: Uuid,
    since: Option<DateTime<Utc>>,
) -> AppResult<HashMap<Option<Uuid>, PrinterPower>> {
    let rows: Vec<PrinterRow> = pool
        .all(
            q(format!(
                r#"
        SELECT p.printer_id, p.power_currency, sum(p.power_wh) AS wh,
               sum(p.power_cost) AS cost
        FROM prints p
        WHERE p.owner_id = $1 AND NOT p.awaiting_print
          AND ($2 IS NULL OR {PRINTED_AT} >= $2)
        GROUP BY p.printer_id, p.power_currency
        "#,
                PRINTED_AT = super::prints::PRINTED_AT
            ))
            .bind(me)
            .bind(since),
        )
        .await?;
    let mut out: HashMap<Option<Uuid>, PrinterPower> = HashMap::new();
    for r in rows {
        let p = out.entry(r.printer_id).or_default();
        if let Some(wh) = r.wh {
            *p.wh.get_or_insert_default() += wh;
        }
        if let (Some(cost), Some(currency)) = (r.cost, r.power_currency) {
            *p.costs.entry(currency.trim().to_string()).or_default() += cost;
        }
    }
    Ok(out)
}

/// All of them together.
pub async fn total(pool: &Db, me: Uuid, since: Option<DateTime<Utc>>) -> AppResult<Power> {
    let mut all = Power::default();
    for p in by_project(pool, me, since, None).await?.into_values() {
        all.seconds += p.seconds;
        for (currency, cost) in p.costs {
            *all.costs.entry(currency).or_default() += cost;
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn the_total_is_rounded_not_the_parts() {
        // Three prints at 0.004 each: 0.012, which is a cent. Rounded one
        // by one they would be nothing.
        let mut p = Power::default();
        for _ in 0..3 {
            *p.costs.entry("USD".into()).or_default() += dec!(0.004);
        }
        assert_eq!(p.cost("USD"), Some((dec!(0.01), "USD".into())));
        // Another currency than the account's now: still shown.
        assert_eq!(p.cost("EUR"), Some((dec!(0.01), "USD".into())));
        assert_eq!(Power::default().cost("USD"), None);
        p.seconds = 5400;
        assert_eq!(p.hours(), dec!(1.5));
    }
}
