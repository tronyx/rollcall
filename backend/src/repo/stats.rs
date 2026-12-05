use super::{prints::PRINTED_AT, spool_access, spools};
use crate::{
    db::{Db, Dec, OptDec, q},
    error::{AppError, AppResult},
    models::{InventoryStats, PrintOutcome, UsageGroup, UsageMonth, UsageStats, UsageTotals},
};
use chrono::{DateTime, Datelike, FixedOffset, TimeZone, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Totals over the spools you can see: yours and those in locations shared
/// with you. Each spool is low by its owner's threshold.
pub async fn inventory_stats(pool: &Db, me: Uuid) -> AppResult<InventoryStats> {
    let sql = format!(
        r#"
        WITH v AS (
            SELECT s.status, s.remaining_weight_g,
                   (s.owner_id <> $1) AS shared,
                   (s.status NOT IN ('empty', 'archived')
                    AND s.remaining_weight_g < st.low_stock_threshold_g) AS is_low_stock
            FROM spools s
            JOIN user_settings st ON st.user_id = s.owner_id
            WHERE {} IS NOT NULL
        )
        SELECT
            count(CASE WHEN status NOT IN ('empty', 'archived') THEN 1 END) AS spools_in_stock,
            count(CASE WHEN status = 'sealed' THEN 1 END)                   AS spools_sealed,
            count(CASE WHEN status = 'active' THEN 1 END)                   AS spools_active,
            count(CASE WHEN status = 'drying' THEN 1 END)                   AS spools_drying,
            count(CASE WHEN status = 'empty' THEN 1 END)                    AS spools_empty,
            -- In grams here; converted below, where the rounding is exact on every backend.
            coalesce(sum(CASE WHEN status NOT IN ('empty', 'archived')
                              THEN remaining_weight_g END), 0)      AS remaining_kg,
            count(CASE WHEN is_low_stock THEN 1 END)                        AS low_stock_count,
            count(CASE WHEN shared AND status NOT IN ('empty', 'archived')
                       THEN 1 END)                                          AS shared_spools_in_stock,
            coalesce(sum(CASE WHEN shared AND status NOT IN ('empty', 'archived')
                              THEN remaining_weight_g END), 0)      AS shared_remaining_kg,
            (SELECT low_stock_threshold_g FROM user_settings WHERE user_id = $1)
                                                                            AS low_stock_threshold_g
        FROM v
        "#,
        spool_access("s.owner_id", "s.location_id", "$1")
    );
    let mut stats: InventoryStats = pool.one(q(sql).bind(me)).await?;

    // An entry with several spools counts each one left; the ones besides
    // the spool in use are still sealed.
    let several = format!(
        r#"
        SELECT s.remaining_weight_g, s.initial_weight_g, s.spool_count,
               (s.owner_id <> $1) AS shared
        FROM spools s
        WHERE {} IS NOT NULL
          AND s.spool_count > 1
          AND s.status NOT IN ('empty', 'archived')
        "#,
        spool_access("s.owner_id", "s.location_id", "$1")
    );
    let rows: Vec<Several> = pool.all(q(several).bind(me)).await?;
    for r in rows {
        let per = spools::per_spool(r.initial_weight_g, r.spool_count);
        let extra = i64::from(
            spools::spools_left(r.remaining_weight_g, per, r.spool_count).saturating_sub(1),
        );
        stats.spools_in_stock += extra;
        stats.spools_sealed += extra;
        if r.shared {
            stats.shared_spools_in_stock += extra;
        }
    }
    stats.remaining_kg = (stats.remaining_kg / Decimal::ONE_THOUSAND)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    stats.shared_remaining_kg = (stats.shared_remaining_kg / Decimal::ONE_THOUSAND)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    Ok(stats)
}

#[derive(sqlx::FromRow)]
struct Several {
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    /// Someone else's spool, in a location shared with you.
    shared: bool,
}

/// Filament one print slot took from a spool, with what's needed to group it.
#[derive(sqlx::FromRow)]
pub(crate) struct UsedSlot {
    pub print_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub outcome: PrintOutcome,
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    #[sqlx(try_from = "Dec")]
    pub grams: Decimal,
    pub material_code: Option<String>,
    pub brand_name: Option<String>,
    #[sqlx(try_from = "OptDec")]
    pub purchase_price: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    pub initial_weight_g: Option<Decimal>,
    pub currency: Option<String>,
}

/// Every slot of your prints that was taken from a spool, since `since`.
/// Slots still waiting for a spool, or skipped, took nothing.
pub(crate) async fn used_slots(
    pool: &Db,
    me: Uuid,
    since: Option<DateTime<Utc>>,
) -> AppResult<Vec<UsedSlot>> {
    Ok(pool
        .all(
            q(format!(
                r#"
        SELECT p.id AS print_id, {PRINTED_AT} AS created_at, p.outcome, p.project_id,
               pj.name AS project_name,
               p.printer_id, pr.name AS printer_name, ps.grams,
               m.code AS material_code, b.name AS brand_name,
               s.purchase_price, s.initial_weight_g, s.currency
        FROM prints p
        JOIN print_slots ps   ON ps.print_id = p.id AND ps.status = 'logged'
        LEFT JOIN projects pj ON pj.id = p.project_id
        LEFT JOIN printers pr ON pr.id = p.printer_id
        LEFT JOIN spools s    ON s.id = ps.spool_id
        LEFT JOIN filaments f ON f.id = s.filament_id
        LEFT JOIN brands b    ON b.id = f.brand_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE p.owner_id = $1 AND ($2 IS NULL OR {PRINTED_AT} >= $2)
        "#
            ))
            .bind(me)
            .bind(since),
        )
        .await?)
}

/// What a slot's grams cost, from its spool's price for the whole spool.
pub(crate) fn slot_cost(s: &UsedSlot) -> Option<(String, Decimal)> {
    match (s.purchase_price, s.initial_weight_g) {
        (Some(p), Some(w)) if w > Decimal::ZERO => Some((
            s.currency.clone().unwrap_or_else(|| "USD".into()),
            p * s.grams / w,
        )),
        _ => None,
    }
}

pub(crate) fn add_cost(costs: &mut BTreeMap<String, Decimal>, s: &UsedSlot) {
    if let Some((currency, amount)) = slot_cost(s) {
        *costs.entry(currency).or_default() += amount;
    }
}

fn round_costs(costs: &mut BTreeMap<String, Decimal>) {
    for v in costs.values_mut() {
        *v = v.round_dp(2);
    }
}

/// The first day of the month `back` months before `now`'s, on `now`'s clock.
fn month_start(now: DateTime<FixedOffset>, back: u32) -> DateTime<FixedOffset> {
    let months = now.year() * 12 + now.month0() as i32 - back as i32;
    now.timezone()
        .with_ymd_and_hms(
            months.div_euclid(12),
            months.rem_euclid(12) as u32 + 1,
            1,
            0,
            0,
            0,
        )
        .single()
        .unwrap_or(now)
}

/// The clock `minutes` east of UTC (west is negative), as a browser gives
/// its own: months start and end at that clock's midnight.
pub fn clock(minutes: i32) -> AppResult<FixedOffset> {
    // No clock on Earth is further from UTC than 14 hours.
    minutes
        .checked_mul(60)
        .filter(|_| (-14 * 60..=14 * 60).contains(&minutes))
        .and_then(FixedOffset::east_opt)
        .ok_or_else(|| {
            AppError::BadRequest(
                "tz is the minutes your clock is ahead of UTC, from -840 to 840".into(),
            )
        })
}

/// `GET /api/stats/usage`: your prints over the last `months` months, by
/// the months of the clock `tz` (see [`clock`]).
pub async fn usage(pool: &Db, me: Uuid, months: u32, tz: FixedOffset) -> AppResult<UsageStats> {
    let months = months.clamp(1, 120);
    let now = crate::db::now().with_timezone(&tz);
    let since = month_start(now, months - 1).with_timezone(&Utc);
    let used = used_slots(pool, me, Some(since)).await?;
    let pending_prints: i64 = pool
        .scalar(
            q(format!(
                r#"
        SELECT count(*) FROM prints p
        WHERE p.owner_id = $1 AND {PRINTED_AT} >= $2 AND NOT p.awaiting_print
          AND EXISTS (SELECT 1 FROM print_slots ps WHERE ps.print_id = p.id AND ps.status = 'pending')
        "#
            ))
            .bind(me)
            .bind(since),
        )
        .await?;
    let mut stats = summarize(&used, now, months, pending_prints);
    let rate = super::power::rate(pool, me).await?;
    let mut seconds = 0i64;
    let mut cost: Option<Decimal> = None;
    for p in super::power::prints(pool, me, &rate, Some(since)).await? {
        seconds += p.seconds;
        if let Some(c) = p.cost {
            *cost.get_or_insert_default() += c;
        }
    }
    stats.totals.hours = (Decimal::from(seconds) / Decimal::from(3600)).round_dp(1);
    stats.totals.power_currency = cost.map(|_| rate.currency.clone());
    stats.totals.power_cost = cost;
    Ok(stats)
}

#[derive(Default)]
struct Acc {
    name: String,
    prints: HashSet<Uuid>,
    grams: Decimal,
    failed_grams: Decimal,
    costs: BTreeMap<String, Decimal>,
}

impl Acc {
    fn add(&mut self, s: &UsedSlot) {
        self.prints.insert(s.print_id);
        self.grams += s.grams;
        if s.outcome == PrintOutcome::Failed {
            self.failed_grams += s.grams;
        }
        add_cost(&mut self.costs, s);
    }
}

/// Most grams first, the first `keep` of them.
fn ranked<K>(
    groups: HashMap<K, Acc>,
    keep: usize,
    id: impl Fn(&K) -> Option<Uuid>,
) -> Vec<UsageGroup> {
    let mut out: Vec<UsageGroup> = groups
        .into_iter()
        .map(|(k, mut a)| {
            let id = id(&k);
            round_costs(&mut a.costs);
            UsageGroup {
                id,
                name: a.name,
                prints: a.prints.len() as i64,
                grams: a.grams.round_dp(1),
                costs: a.costs,
            }
        })
        .collect();
    out.sort_by(|a, b| b.grams.cmp(&a.grams).then_with(|| a.name.cmp(&b.name)));
    out.truncate(keep);
    out
}

/// `used` by month and by what it was, for the `months` months up to
/// `now`'s. A print belongs to the month it was in on `now`'s clock.
fn summarize(
    used: &[UsedSlot],
    now: DateTime<FixedOffset>,
    months: u32,
    pending_prints: i64,
) -> UsageStats {
    let since = month_start(now, months - 1);
    let mut totals = UsageTotals {
        pending_prints,
        ..Default::default()
    };
    let mut prints = HashSet::new();
    let mut failed = HashSet::new();
    let mut by_month: BTreeMap<String, Acc> = (0..months)
        .map(|i| {
            let m = month_start(now, months - 1 - i);
            (m.format("%Y-%m").to_string(), Default::default())
        })
        .collect();
    // Materials and brands by name; printers and projects by id.
    let mut material: HashMap<String, Acc> = HashMap::new();
    let mut brand: HashMap<String, Acc> = HashMap::new();
    let mut printer: HashMap<Option<Uuid>, Acc> = HashMap::new();
    let mut project: HashMap<Uuid, Acc> = HashMap::new();

    for s in used.iter().filter(|s| s.created_at >= since) {
        prints.insert(s.print_id);
        totals.grams += s.grams;
        add_cost(&mut totals.costs, s);
        let is_failed = s.outcome == PrintOutcome::Failed;
        if is_failed {
            failed.insert(s.print_id);
            totals.failed_grams += s.grams;
            add_cost(&mut totals.failed_costs, s);
        }
        let key = s
            .created_at
            .with_timezone(&now.timezone())
            .format("%Y-%m")
            .to_string();
        if let Some(m) = by_month.get_mut(&key) {
            m.add(s);
        }

        let mat = s.material_code.clone().unwrap_or_else(|| "Unknown".into());
        let a = material.entry(mat.clone()).or_default();
        a.name = mat;
        a.add(s);

        let br = s.brand_name.clone().unwrap_or_else(|| "Unknown".into());
        let a = brand.entry(br.clone()).or_default();
        a.name = br;
        a.add(s);

        let a = printer.entry(s.printer_id).or_default();
        a.name = s
            .printer_name
            .clone()
            .unwrap_or_else(|| "Slicer or by hand".into());
        a.add(s);

        if let (Some(pid), Some(name)) = (s.project_id, &s.project_name) {
            let a = project.entry(pid).or_default();
            a.name = name.clone();
            a.add(s);
        }
    }
    totals.prints = prints.len() as i64;
    totals.failed_prints = failed.len() as i64;
    totals.grams = totals.grams.round_dp(1);
    totals.failed_grams = totals.failed_grams.round_dp(1);
    round_costs(&mut totals.costs);
    round_costs(&mut totals.failed_costs);

    UsageStats {
        totals,
        months: by_month
            .into_iter()
            .map(|(month, mut a)| {
                round_costs(&mut a.costs);
                UsageMonth {
                    month,
                    prints: a.prints.len() as i64,
                    grams: a.grams.round_dp(1),
                    failed_grams: a.failed_grams.round_dp(1),
                    costs: a.costs,
                }
            })
            .collect(),
        by_material: ranked(material, 20, |_| None),
        by_brand: ranked(brand, 20, |_| None),
        by_printer: ranked(printer, 20, |k| *k),
        top_projects: ranked(project, 10, |k| Some(*k)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    #[test]
    fn months_back() {
        let now = utc(2026, 3, 15, 12).fixed_offset();
        assert_eq!(month_start(now, 0), utc(2026, 3, 1, 0));
        assert_eq!(month_start(now, 2), utc(2026, 1, 1, 0));
        assert_eq!(month_start(now, 3), utc(2025, 12, 1, 0));
        assert_eq!(month_start(now, 14), utc(2025, 1, 1, 0));
        // On a clock five hours behind UTC, March starts five hours later.
        let est = clock(-300).unwrap();
        let now = utc(2026, 3, 15, 12).with_timezone(&est);
        assert_eq!(month_start(now, 0), utc(2026, 3, 1, 5));
        // And at 02:00 UTC on the 1st it is still February there.
        let now = utc(2026, 3, 1, 2).with_timezone(&est);
        assert_eq!(month_start(now, 0), utc(2026, 2, 1, 5));
    }

    #[test]
    fn clocks() {
        assert_eq!(clock(0).unwrap().local_minus_utc(), 0);
        assert_eq!(clock(-300).unwrap().local_minus_utc(), -5 * 3600);
        assert_eq!(clock(840).unwrap().local_minus_utc(), 14 * 3600);
        assert!(clock(841).is_err());
        assert!(clock(-100_000).is_err());
        assert!(clock(i32::MAX).is_err());
    }

    fn slot(at: DateTime<Utc>, grams: i64) -> UsedSlot {
        UsedSlot {
            print_id: Uuid::now_v7(),
            created_at: at,
            outcome: PrintOutcome::Success,
            project_id: None,
            project_name: None,
            printer_id: None,
            printer_name: None,
            grams: Decimal::from(grams),
            material_code: Some("PLA".into()),
            brand_name: None,
            purchase_price: None,
            initial_weight_g: None,
            currency: None,
        }
    }

    #[test]
    fn a_print_counts_in_its_month_on_the_accounts_clock() {
        // Printed at 02:00 UTC on 1 March: the evening of 28 February in
        // New York, already March in Berlin.
        let used = [slot(utc(2026, 3, 1, 2), 10), slot(utc(2026, 3, 10, 12), 5)];
        let now = utc(2026, 3, 15, 12);
        let grams = |tz: i32| -> Vec<(String, String)> {
            summarize(&used, now.with_timezone(&clock(tz).unwrap()), 2, 0)
                .months
                .into_iter()
                .map(|m| (m.month, m.grams.to_string()))
                .collect()
        };
        let months = |feb: &str, mar: &str| {
            vec![
                ("2026-02".to_string(), feb.to_string()),
                ("2026-03".to_string(), mar.to_string()),
            ]
        };
        assert_eq!(grams(0), months("0", "15"));
        assert_eq!(grams(60), months("0", "15"));
        assert_eq!(grams(-300), months("10", "5"));
    }
}
