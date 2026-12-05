//! What prints cost in electricity: how long each ran, what its printer
//! draws (or the default printer, for a print from the slicer), and what a
//! kWh costs in your settings.

use crate::{
    db::{Db, OptDec, q},
    error::AppResult,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Your rate and default printer, to price prints with.
#[derive(Debug, Clone, Default)]
pub struct Rate {
    /// Per kWh; None leaves power out.
    pub per_kwh: Option<Decimal>,
    pub currency: String,
    /// The default printer's watts, for prints without a printer.
    pub default_w: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct RateRow {
    #[sqlx(try_from = "OptDec")]
    electricity_rate: Option<Decimal>,
    default_currency: String,
    default_w: Option<i32>,
}

pub async fn rate(pool: &Db, me: Uuid) -> AppResult<Rate> {
    let row: Option<RateRow> = pool
        .opt(
            q(r#"
        SELECT us.electricity_rate, us.default_currency,
               (SELECT pr.power_w FROM printers pr
                WHERE pr.owner_id = us.user_id AND pr.is_default
                ORDER BY pr.id LIMIT 1) AS default_w
        FROM user_settings us WHERE us.user_id = $1
        "#)
            .bind(me),
        )
        .await?;
    Ok(row
        .map(|r| Rate {
            per_kwh: r.electricity_rate,
            currency: r.default_currency,
            default_w: r.default_w,
        })
        .unwrap_or_default())
}

impl Rate {
    /// What `seconds` on a printer drawing `watts` cost, to the cent. None
    /// without a rate, a time, or watts for the printer.
    pub fn cost(&self, seconds: Option<i32>, watts: Option<i32>) -> Option<Decimal> {
        let rate = self.per_kwh?;
        let seconds = Decimal::from(seconds?);
        let watts = Decimal::from(watts.or(self.default_w)?);
        Some((seconds / Decimal::from(3600) * watts / Decimal::from(1000) * rate).round_dp(2))
    }
}

/// One print's time and power cost, for totals.
#[derive(Debug, Clone)]
pub struct PrintPower {
    pub project_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub seconds: i64,
    pub cost: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct PowerRow {
    project_id: Option<Uuid>,
    created_at: DateTime<Utc>,
    duration_s: i32,
    power_w: Option<i32>,
}

/// Every print of yours with a known time, since `since`.
pub async fn prints(
    pool: &Db,
    me: Uuid,
    rate: &Rate,
    since: Option<DateTime<Utc>>,
) -> AppResult<Vec<PrintPower>> {
    let rows: Vec<PowerRow> = pool
        .all(
            q(format!(
                r#"
        SELECT p.project_id, {PRINTED_AT} AS created_at, p.duration_s, pr.power_w
        FROM prints p
        LEFT JOIN printers pr ON pr.id = p.printer_id
        WHERE p.owner_id = $1 AND p.duration_s IS NOT NULL AND NOT p.awaiting_print
          AND ($2 IS NULL OR {PRINTED_AT} >= $2)
        "#,
                PRINTED_AT = super::prints::PRINTED_AT
            ))
            .bind(me)
            .bind(since),
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| PrintPower {
            project_id: r.project_id,
            created_at: r.created_at,
            seconds: r.duration_s.into(),
            cost: rate.cost(Some(r.duration_s), r.power_w),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_a_print() {
        let r = Rate {
            per_kwh: Some(Decimal::new(30, 2)),
            currency: "USD".into(),
            default_w: Some(150),
        };
        // 2 h at 300 W = 0.6 kWh at 0.30 = 0.18.
        assert_eq!(r.cost(Some(7200), Some(300)), Some(Decimal::new(18, 2)));
        // The default printer's 150 W.
        assert_eq!(r.cost(Some(7200), None), Some(Decimal::new(9, 2)));
        assert_eq!(r.cost(None, Some(300)), None);
        let none = Rate { per_kwh: None, ..r };
        assert_eq!(none.cost(Some(7200), Some(300)), None);
    }
}
