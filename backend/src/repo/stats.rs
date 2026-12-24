use super::{prints::PRINTED_AT, spool_visible, spools};
use crate::{
    db::{Db, Dec, OptDec, q},
    error::{AppError, AppResult},
    models::{
        FailureReasonCount, FilamentRecord, HomeCosts, InventoryStats, ModelRecord,
        PrintFailureReason, PrintOutcome, PrintRecord, UsageGroup, UsageMonth, UsageRecords,
        UsageStats, UsageTotals, ValueLeft,
    },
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
                   {low} AS is_low_stock
            FROM spools s
            JOIN user_settings st ON st.user_id = s.owner_id
            WHERE {}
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
        spool_visible("s.owner_id", "s.location_id", "$1"),
        low = super::LOW_STOCK,
    );
    let mut stats: InventoryStats = pool.one(q(sql).bind(me)).await?;

    // An entry with several spools counts each one left; the ones besides
    // the spool in use are still sealed.
    let several = format!(
        r#"
        SELECT s.remaining_weight_g, s.initial_weight_g, s.spool_count,
               (s.owner_id <> $1) AS shared
        FROM spools s
        WHERE {}
          AND s.spool_count > 1
          AND s.status NOT IN ('empty', 'archived')
        "#,
        spool_visible("s.owner_id", "s.location_id", "$1")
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
    // What your own filament is worth: the price times the share left.
    let priced: Vec<Priced> = pool
        .all(
            q(
                "SELECT s.purchase_price, s.initial_weight_g, s.remaining_weight_g, s.currency, \
                        s.spool_count \
               FROM spools s \
               WHERE s.owner_id = $1 AND s.status NOT IN ('empty', 'archived')",
            )
            .bind(me),
        )
        .await?;
    let mut worth: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut spools_in: BTreeMap<String, i64> = BTreeMap::new();
    for p in priced {
        match p.purchase_price {
            Some(price) if p.initial_weight_g > Decimal::ZERO => {
                let left = p.remaining_weight_g.max(Decimal::ZERO);
                let currency = p.currency.trim().to_string();
                // Each roll of an entry counts.
                *spools_in.entry(currency.clone()).or_default() += i64::from(p.spool_count);
                *worth.entry(currency).or_default() += price * left / p.initial_weight_g;
            }
            _ => stats.unpriced_spools += 1,
        }
    }
    // Other currencies are added into yours where there's a rate.
    let home = super::power::currency(pool, me).await?;
    let folded = super::rates::load(pool).await?.fold(&worth, &home);
    stats.value_converted = folded
        .converted
        .iter()
        .map(|c| spools_in.get(c).copied().unwrap_or(0))
        .sum();
    stats.value_rates_date = folded.date;
    let mut value_left: Vec<ValueLeft> = folded
        .amounts
        .into_iter()
        .map(|(currency, amount)| ValueLeft {
            currency,
            amount: amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        })
        .collect();
    let converted = stats.value_converted > 0;
    value_left.sort_by_key(|v| {
        (
            !(converted && v.currency == home),
            std::cmp::Reverse(v.amount),
        )
    });
    stats.value_left = value_left;

    stats.remaining_kg = (stats.remaining_kg / Decimal::ONE_THOUSAND)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    stats.shared_remaining_kg = (stats.shared_remaining_kg / Decimal::ONE_THOUSAND)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    Ok(stats)
}

/// The names you've typed as where a spool or an equipment item came from,
/// each once (ignoring case and spaces around it), most used first.
pub async fn stores(pool: &Db, me: Uuid) -> AppResult<Vec<String>> {
    let names: Vec<(String,)> = pool
        .all(
            q("SELECT vendor FROM spools WHERE owner_id = $1 AND vendor IS NOT NULL \
               UNION ALL \
               SELECT acquired_from FROM equipment WHERE owner_id = $1 AND acquired_from IS NOT NULL")
            .bind(me),
        )
        .await?;
    let mut seen: HashMap<String, (String, usize)> = HashMap::new();
    for (name,) in names {
        let name = name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        seen.entry(name.to_lowercase())
            .or_insert_with(|| (name.clone(), 0))
            .1 += 1;
    }
    let mut out: Vec<(String, usize)> = seen.into_values().collect();
    out.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    Ok(out.into_iter().map(|(n, _)| n).collect())
}

#[derive(sqlx::FromRow)]
struct Priced {
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    currency: String,
    spool_count: i32,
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

/// Filament one print slot took from a spool, with what's needed to group
/// it: what the filament was and cost when it was taken (see
/// [`super::snapshots`]), so a spool deleted since still counts as what it was.
#[derive(sqlx::FromRow)]
pub(crate) struct UsedSlot {
    pub print_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub outcome: PrintOutcome,
    pub failure_reason: Option<PrintFailureReason>,
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    #[sqlx(try_from = "Dec")]
    pub grams: Decimal,
    pub material_code: Option<String>,
    pub brand_name: Option<String>,
    #[sqlx(try_from = "OptDec")]
    pub cost: Option<Decimal>,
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
        SELECT p.id AS print_id, {PRINTED_AT} AS created_at, p.outcome, p.failure_reason,
               p.project_id,
               pj.name AS project_name,
               p.printer_id, pr.name AS printer_name, ps.grams,
               ps.material_code, ps.brand_name, ps.cost, ps.currency
        FROM prints p
        JOIN print_slots ps   ON ps.print_id = p.id AND ps.status = 'logged'
        LEFT JOIN projects pj ON pj.id = p.project_id
        LEFT JOIN printers pr ON pr.id = p.printer_id
        WHERE p.owner_id = $1 AND ($2 IS NULL OR {PRINTED_AT} >= $2)
        "#
            ))
            .bind(me)
            .bind(since),
        )
        .await?)
}

/// Filament that left a spool some other way than a logged print: one
/// weigh-in, quick deduct or correction from the weight history, as kept
/// in `other_use`. Negative grams put filament back.
#[derive(sqlx::FromRow)]
pub(crate) struct OtherUse {
    pub spool_id: Uuid,
    pub created_at: DateTime<Utc>,
    #[sqlx(try_from = "Dec")]
    pub grams: Decimal,
    #[sqlx(try_from = "OptDec")]
    pub cost: Option<Decimal>,
    pub currency: Option<String>,
    pub material_code: Option<String>,
    pub brand_name: Option<String>,
}

async fn other_use(pool: &Db, me: Uuid, since: DateTime<Utc>) -> AppResult<Vec<OtherUse>> {
    Ok(pool
        .all(
            q(r#"
        SELECT spool_id, created_at, grams, cost, currency, material_code, brand_name
        FROM other_use
        WHERE owner_id = $1 AND created_at >= $2
        ORDER BY created_at, id
        "#)
            .bind(me)
            .bind(since),
        )
        .await?)
}

/// What a slot's grams cost when they were taken, with the currency.
pub(crate) fn slot_cost(s: &UsedSlot) -> Option<(String, Decimal)> {
    s.cost.map(|c| (currency_or_usd(s.currency.as_deref()), c))
}

fn currency_or_usd(c: Option<&str>) -> String {
    c.map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or("USD")
        .to_string()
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
    let other = other_use(pool, me, since).await?;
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
    let mut stats = summarize(&used, &other, now, months, pending_prints);
    // Each print's electricity was priced when it was logged; the amounts
    // are added up as kept and the total rounded.
    let power = super::power::total(pool, me, Some(since)).await?;
    let currency = super::power::currency(pool, me).await?;
    stats.totals.hours = power.hours();
    if let Some((cost, currency)) = power.cost(&currency) {
        stats.totals.power_cost = Some(cost);
        stats.totals.power_currency = Some(currency);
    }
    // Each printer's own: the groups were made from slots, so a printer is
    // only here when it took filament in range.
    let by_printer = super::power::by_printer(pool, me, Some(since)).await?;
    for g in &mut stats.by_printer {
        let Some(p) = by_printer.get(&g.id) else {
            continue;
        };
        g.power_kwh = p.wh.map(|wh| {
            (wh / Decimal::ONE_THOUSAND)
                .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
        });
        if let Some((cost, currency)) = p.power().cost(&currency) {
            g.power_cost = Some(cost);
            g.power_currency = Some(currency);
        }
    }
    stats.records = records(pool, me, since).await?;
    let rates = super::rates::load(pool).await?;
    stats.totals.home = home_costs(&stats.totals, &power.costs, &rates, &currency);
    Ok(stats)
}

/// The cost totals added up in `home`, or None when nothing was converted.
fn home_costs(
    t: &UsageTotals,
    power: &BTreeMap<String, Decimal>,
    rates: &super::rates::Rates,
    home: &str,
) -> Option<HomeCosts> {
    let add = |a: &BTreeMap<String, Decimal>, b: &BTreeMap<String, Decimal>| {
        let mut out = a.clone();
        for (c, v) in b {
            *out.entry(c.clone()).or_default() += *v;
        }
        out
    };
    let filament = add(&t.costs, &t.other_costs);
    let total = add(&filament, power);
    let parts = [
        rates.fold(&filament, home),
        rates.fold(&t.failed_costs, home),
        rates.fold(&t.other_costs, home),
        rates.fold(&total, home),
    ];
    let converted: std::collections::BTreeSet<String> =
        parts.iter().flat_map(|f| f.converted.clone()).collect();
    let rates_date = parts.iter().filter_map(|f| f.date).min()?;
    let [filament, failed, other, total] = parts.map(|f| {
        let mut amounts = f.amounts;
        round_costs(&mut amounts);
        amounts
    });
    Some(HomeCosts {
        currency: home.to_string(),
        filament,
        failed,
        other,
        total,
        converted: converted.into_iter().collect(),
        rates_date,
    })
}

/// One successful print in range, with what it took.
#[derive(sqlx::FromRow)]
struct RecordPrint {
    id: Uuid,
    name: String,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    printer_name: Option<String>,
    duration_s: Option<i32>,
    printed_at: DateTime<Utc>,
    /// Over its logged slots; None when it has none.
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
}

/// One logged slot of a successful print in range, with its filament as it
/// is now (when it still exists) and as it was when the filament was taken.
#[derive(sqlx::FromRow)]
struct RecordSlot {
    print_id: Uuid,
    slot: i16,
    printed_at: DateTime<Utc>,
    filament_id: Option<Uuid>,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
    brand_name: Option<String>,
    material_code: Option<String>,
    color_name: Option<String>,
    spool_color_hex: Option<String>,
    f_brand: Option<String>,
    f_material: Option<String>,
    f_product: Option<String>,
    f_color: Option<String>,
    f_color_hex: Option<String>,
}

/// "Brand Product · Color", leaving out what is empty.
fn filament_name(brand: Option<&str>, product: Option<&str>, color: Option<&str>) -> String {
    fn part(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|s| !s.is_empty())
    }
    let head: Vec<&str> = [part(brand), part(product)].into_iter().flatten().collect();
    match (head.is_empty(), part(color)) {
        (_, None) => head.join(" "),
        (true, Some(c)) => c.to_string(),
        (false, Some(c)) => format!("{} · {c}", head.join(" ")),
    }
}

struct ModelAcc {
    name: String,
    prints: i64,
    /// The latest of its prints, to settle a tie.
    latest: (DateTime<Utc>, Uuid),
}

#[derive(Default)]
struct FilamentAcc {
    filament_id: Option<Uuid>,
    name: String,
    color_hex: Option<String>,
    grams: Decimal,
    prints: HashSet<Uuid>,
    /// The latest of its prints, to settle a tie.
    latest: Option<(DateTime<Utc>, Uuid)>,
    /// The slot the name and colour come from: the newest one.
    shown: Option<(DateTime<Utc>, Uuid, i16)>,
}

/// The records of your successful prints since `since`. A failed print, or
/// one still waiting to be printed, holds none. Ties go to the more recent
/// print (then the higher id), or for a model or filament, the one printed
/// most recently.
async fn records(pool: &Db, me: Uuid, since: DateTime<Utc>) -> AppResult<UsageRecords> {
    let prints: Vec<RecordPrint> = pool
        .all(
            q(format!(
                r#"
        SELECT p.id, p.name, p.model_id, m.name AS model_name, pr.name AS printer_name,
               p.duration_s, {PRINTED_AT} AS printed_at, sum(ps.grams) AS grams
        FROM prints p
        LEFT JOIN models m ON m.id = p.model_id
        LEFT JOIN printers pr ON pr.id = p.printer_id
        LEFT JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        WHERE p.owner_id = $1 AND p.outcome = 'success' AND NOT p.awaiting_print
          AND {PRINTED_AT} >= $2
        GROUP BY p.id, p.name, p.model_id, m.name, pr.name, p.duration_s, {PRINTED_AT}
        "#
            ))
            .bind(me)
            .bind(since),
        )
        .await?;
    let slots: Vec<RecordSlot> = pool
        .all(
            q(format!(
                r#"
        SELECT ps.print_id, ps.slot, {PRINTED_AT} AS printed_at, ps.filament_id, ps.grams,
               ps.brand_name, ps.material_code, ps.color_name, ps.spool_color_hex,
               b.name AS f_brand, mt.code AS f_material, f.product_name AS f_product,
               f.color_name AS f_color, f.color_hex AS f_color_hex
        FROM prints p
        JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        LEFT JOIN filaments f ON f.id = ps.filament_id
        LEFT JOIN brands b ON b.id = f.brand_id
        LEFT JOIN materials mt ON mt.id = f.material_id
        WHERE p.owner_id = $1 AND p.outcome = 'success' AND NOT p.awaiting_print
          AND {PRINTED_AT} >= $2
        "#
            ))
            .bind(me)
            .bind(since),
        )
        .await?;

    let mut out = UsageRecords::default();

    // Most printed model: by prints, then the one printed most recently.
    let mut models: HashMap<Uuid, ModelAcc> = HashMap::new();
    for p in &prints {
        if let (Some(id), Some(name)) = (p.model_id, &p.model_name) {
            let e = models.entry(id).or_insert_with(|| ModelAcc {
                name: name.clone(),
                prints: 0,
                latest: (p.printed_at, p.id),
            });
            e.prints += 1;
            e.latest = e.latest.max((p.printed_at, p.id));
        }
    }
    out.most_printed_model = models
        .into_iter()
        .max_by_key(|(_, m)| (m.prints, m.latest))
        .map(|(id, m)| ModelRecord {
            id,
            name: m.name,
            prints: m.prints,
        });

    // Favorite filament: by grams, then the one printed most recently, then
    // by filament (or name, for one no longer in the catalog), so an exact
    // tie always goes the same way. A print counts once however many slots
    // it used it in.
    let mut filaments: HashMap<(Option<Uuid>, String), FilamentAcc> = HashMap::new();
    for s in &slots {
        let name = if s.filament_id.is_some() && s.f_color.is_some() {
            filament_name(
                s.f_brand.as_deref(),
                s.f_product.as_deref().or(s.f_material.as_deref()),
                s.f_color.as_deref(),
            )
        } else {
            filament_name(
                s.brand_name.as_deref(),
                s.material_code.as_deref(),
                s.color_name.as_deref(),
            )
        };
        let key = match s.filament_id {
            Some(id) => (Some(id), String::new()),
            None => (None, name.clone()),
        };
        let a = filaments.entry(key).or_default();
        // The name and colour follow the newest slot, so they don't depend on
        // the order the rows came back in.
        let at = Some((s.printed_at, s.print_id, s.slot));
        if at > a.shown {
            a.shown = at;
            a.filament_id = s.filament_id;
            a.name = name;
            a.color_hex = s.f_color_hex.clone().or_else(|| s.spool_color_hex.clone());
        }
        a.grams += s.grams;
        a.prints.insert(s.print_id);
        a.latest = a.latest.max(Some((s.printed_at, s.print_id)));
    }
    out.favorite_filament = filaments
        .into_iter()
        .max_by_key(|(key, a)| (a.grams, a.latest, std::cmp::Reverse(key.clone())))
        .map(|(_, a)| FilamentRecord {
            filament_id: a.filament_id,
            name: a.name,
            color_hex: a.color_hex,
            grams: a.grams.round_dp(1),
            prints: a.prints.len() as i64,
        });

    // The print records. The key puts the more recent print last on a tie,
    // so `max_by_key` picks it.
    let record = |p: &RecordPrint| PrintRecord {
        id: p.id,
        name: p.name.clone(),
        model_id: p.model_id,
        printer_name: p.printer_name.clone(),
        duration_s: p.duration_s,
        grams: p.grams.unwrap_or_default().round_dp(1),
    };
    let when = |p: &RecordPrint| (p.printed_at, p.id);
    let timed = || {
        prints
            .iter()
            .filter(|p| p.duration_s.is_some_and(|d| d > 0))
    };
    let weighed = || {
        prints
            .iter()
            .filter(|p| p.grams.is_some_and(|g| g > Decimal::ZERO))
    };
    out.longest_print = timed().max_by_key(|p| (p.duration_s, when(p))).map(record);
    out.shortest_print = timed()
        .max_by_key(|p| (std::cmp::Reverse(p.duration_s), when(p)))
        .map(record);
    out.most_filament = weighed().max_by_key(|p| (p.grams, when(p))).map(record);
    out.least_filament = weighed()
        .max_by_key(|p| (std::cmp::Reverse(p.grams), when(p)))
        .map(record);
    Ok(out)
}

#[derive(Default)]
struct Acc {
    name: String,
    prints: HashSet<Uuid>,
    failed: HashSet<Uuid>,
    grams: Decimal,
    failed_grams: Decimal,
    costs: BTreeMap<String, Decimal>,
    other_grams: Decimal,
    other_costs: BTreeMap<String, Decimal>,
}

/// What one spool lost in one month besides its prints: the weigh-ins,
/// quick deducts and corrections of that month added together, so one that
/// put filament back (a weigh-in that read more than Rollcall thought, an
/// undo) takes away from the ones that took it. Never less than nothing.
#[derive(Default)]
struct Net {
    grams: Decimal,
    costs: BTreeMap<String, Decimal>,
    material: Option<String>,
    brand: Option<String>,
}

impl Acc {
    fn add(&mut self, s: &UsedSlot) {
        self.prints.insert(s.print_id);
        self.grams += s.grams;
        if s.outcome == PrintOutcome::Failed {
            self.failed.insert(s.print_id);
            self.failed_grams += s.grams;
        }
        add_cost(&mut self.costs, s);
    }

    fn add_other(&mut self, n: &Net) {
        self.other_grams += n.grams;
        for (currency, cost) in &n.costs {
            if *cost > Decimal::ZERO {
                *self.other_costs.entry(currency.clone()).or_default() += *cost;
            }
        }
    }
}

/// Most grams first (prints and other use together), the first `keep` of them.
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
            round_costs(&mut a.other_costs);
            UsageGroup {
                id,
                name: a.name,
                prints: a.prints.len() as i64,
                failed_prints: a.failed.len() as i64,
                grams: a.grams.round_dp(1),
                costs: a.costs,
                other_grams: a.other_grams.round_dp(1),
                other_costs: a.other_costs,
                power_kwh: None,
                power_cost: None,
                power_currency: None,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (b.grams + b.other_grams)
            .cmp(&(a.grams + a.other_grams))
            .then_with(|| a.name.cmp(&b.name))
    });
    out.truncate(keep);
    out
}

/// Failed prints by why: most prints first, then most grams, then the
/// reason's name, with the ones nobody gave a reason for last on a tie.
fn by_reason(reasons: HashMap<Option<PrintFailureReason>, Acc>) -> Vec<FailureReasonCount> {
    let mut out: Vec<FailureReasonCount> = reasons
        .into_iter()
        .map(|(reason, a)| FailureReasonCount {
            reason,
            prints: a.prints.len() as i64,
            grams: a.grams.round_dp(1),
        })
        .collect();
    out.sort_by(|a, b| {
        b.prints
            .cmp(&a.prints)
            .then_with(|| b.grams.cmp(&a.grams))
            .then_with(|| a.reason.is_none().cmp(&b.reason.is_none()))
            .then_with(|| {
                a.reason
                    .map(PrintFailureReason::as_str)
                    .cmp(&b.reason.map(PrintFailureReason::as_str))
            })
    });
    out
}

/// `used` by month and by what it was, for the `months` months up to
/// `now`'s. A print belongs to the month it was in on `now`'s clock.
fn summarize(
    used: &[UsedSlot],
    other: &[OtherUse],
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
    let mut reasons: HashMap<Option<PrintFailureReason>, Acc> = HashMap::new();

    for s in used.iter().filter(|s| s.created_at >= since) {
        prints.insert(s.print_id);
        totals.grams += s.grams;
        add_cost(&mut totals.costs, s);
        let is_failed = s.outcome == PrintOutcome::Failed;
        if is_failed {
            failed.insert(s.print_id);
            totals.failed_grams += s.grams;
            add_cost(&mut totals.failed_costs, s);
            reasons.entry(s.failure_reason).or_default().add(s);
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
    // Other use, a spool and a month at a time.
    let mut nets: BTreeMap<(Uuid, String), Net> = BTreeMap::new();
    for o in other.iter().filter(|o| o.created_at >= since) {
        let month = o
            .created_at
            .with_timezone(&now.timezone())
            .format("%Y-%m")
            .to_string();
        let n = nets.entry((o.spool_id, month)).or_default();
        n.grams += o.grams;
        if let Some(cost) = o.cost {
            *n.costs
                .entry(currency_or_usd(o.currency.as_deref()))
                .or_default() += cost;
        }
        // Named as it was at the latest change.
        n.material = o.material_code.clone().or(n.material.take());
        n.brand = o.brand_name.clone().or(n.brand.take());
    }
    let mut other_total = Acc::default();
    for ((_, month), n) in nets.iter().filter(|(_, n)| n.grams > Decimal::ZERO) {
        other_total.add_other(n);
        if let Some(m) = by_month.get_mut(month) {
            m.add_other(n);
        }
        let mat = n.material.clone().unwrap_or_else(|| "Unknown".into());
        let a = material.entry(mat.clone()).or_default();
        a.name = mat;
        a.add_other(n);
        let br = n.brand.clone().unwrap_or_else(|| "Unknown".into());
        let a = brand.entry(br.clone()).or_default();
        a.name = br;
        a.add_other(n);
    }
    totals.other_grams = other_total.other_grams.round_dp(1);
    totals.other_costs = other_total.other_costs;
    round_costs(&mut totals.other_costs);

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
                round_costs(&mut a.other_costs);
                UsageMonth {
                    month,
                    prints: a.prints.len() as i64,
                    grams: a.grams.round_dp(1),
                    failed_grams: a.failed_grams.round_dp(1),
                    costs: a.costs,
                    other_grams: a.other_grams.round_dp(1),
                    other_costs: a.other_costs,
                }
            })
            .collect(),
        by_material: ranked(material, 20, |_| None),
        by_brand: ranked(brand, 20, |_| None),
        by_printer: ranked(printer, 20, |k| *k),
        top_projects: ranked(project, 10, |k| Some(*k)),
        failure_reasons: by_reason(reasons),
        records: Default::default(),
    }
}

/// A pair the slicer put under this many grams says more about the scale
/// than the slicer, so it's left out.
const MIN_SLICER_G: Decimal = Decimal::from_parts(20, 0, 0, false, 0);
/// A pair whose scale grams are under half or over twice the slicer's is
/// a bad reading (or a change nobody logged), not the slicer being off.
const MIN_RATIO: Decimal = Decimal::from_parts(5, 0, 0, false, 1);
const MAX_RATIO: Decimal = Decimal::from_parts(2, 0, 0, false, 0);
/// Two weigh-ins whose implied empty-spool weights differ by this much
/// or more were taken with different tares.
const TARE_SLACK: Decimal = Decimal::from_parts(5, 0, 0, false, 1);

/// One line of the weight log of one of your spools, with the print that
/// took it (for a print's line, while a logged slot still points at it).
#[derive(sqlx::FromRow)]
struct AccuracyEvent {
    id: i64,
    spool_id: Uuid,
    kind: crate::models::WeightEventKind,
    #[sqlx(try_from = "Dec")]
    delta_g: Decimal,
    #[sqlx(try_from = "Dec")]
    weight_after_g: Decimal,
    #[sqlx(try_from = "OptDec")]
    gross_reading_g: Option<Decimal>,
    created_at: DateTime<Utc>,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    filament_id: Uuid,
    f_brand: Option<String>,
    f_material: Option<String>,
    f_product: Option<String>,
    f_color: Option<String>,
    f_color_hex: Option<String>,
    /// The print whose slot took this line; None once it's undone.
    slot_print: Option<Uuid>,
    #[sqlx(try_from = "OptDec")]
    slot_grams: Option<Decimal>,
    print_owner: Option<Uuid>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    duration_s: Option<i32>,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
}

/// What a pair's prints were printed on so far.
#[derive(Clone, Copy, PartialEq)]
enum PairPrinter {
    /// No print yet.
    None,
    One(Uuid),
    /// More than one printer, or a print on none.
    Mixed,
}

/// A weigh-in that opens or closes a pair.
#[derive(Clone, Copy)]
struct Reading {
    id: i64,
    at: DateTime<Utc>,
    after: Decimal,
    /// The empty spool's weight the reading was taken with, when it can be
    /// told: a reading of one spool that wasn't cut off at 0 g.
    tare: Option<Decimal>,
    /// At or under the empty spool, so shown as 0 g: the real drop is unknown.
    clamped: bool,
}

impl Reading {
    fn of(e: &AccuracyEvent) -> Self {
        let clamped = e.weight_after_g <= Decimal::ZERO;
        Self {
            id: e.id,
            at: e.created_at,
            after: e.weight_after_g,
            tare: e
                .gross_reading_g
                .filter(|_| e.spool_count == 1 && !clamped)
                .map(|g| g - e.weight_after_g),
            clamped,
        }
    }
}

/// The prints and other changes since a pair's opening weigh-in.
struct Between {
    slicer: Decimal,
    printer: PairPrinter,
    /// Something besides a print changed the weight.
    broken: bool,
    /// Anything at all came after the opening weigh-in.
    any: bool,
}

impl Between {
    const NONE: Self = Self {
        slicer: Decimal::ZERO,
        printer: PairPrinter::None,
        broken: false,
        any: false,
    };
}

#[derive(Default)]
struct AccuracyAcc {
    name: String,
    color_hex: Option<String>,
    pairs: i64,
    weigh_ins: HashSet<i64>,
    slicer_g: Decimal,
    scale_g: Decimal,
}

/// The scale's grams against the slicer's, as a percentage difference.
fn accuracy_percent(slicer: Decimal, scale: Decimal) -> Decimal {
    ((scale - slicer) * Decimal::ONE_HUNDRED / slicer)
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero)
}

/// The pairs of one spool's weight log, oldest first.
struct SpoolPairs<'a> {
    since: DateTime<Utc>,
    me: Uuid,
    groups: &'a mut HashMap<(Uuid, Option<Uuid>), AccuracyAcc>,
    skipped: &'a mut i64,
}

impl SpoolPairs<'_> {
    fn read(&mut self, events: &[&AccuracyEvent]) {
        use crate::models::WeightEventKind;
        let Some(first) = events.first() else {
            return;
        };
        // When each of the spool's prints ran. A scale that reports while
        // the spool prints logs weigh-ins on the way down; those say
        // nothing about the whole print, so they neither open nor close a
        // pair. A print with no start or time of its own has no window.
        let windows: Vec<(DateTime<Utc>, DateTime<Utc>)> = events
            .iter()
            .filter(|e| e.kind == WeightEventKind::Print && e.slot_print.is_some())
            .filter_map(|e| {
                let end = e.finished_at.unwrap_or(e.created_at);
                let start = e.started_at.or_else(|| {
                    e.duration_s
                        .map(|d| end - chrono::Duration::seconds(i64::from(d)))
                })?;
                (start < end).then_some((start, end))
            })
            .collect();
        let printing = |at: DateTime<Utc>| windows.iter().any(|(s, e)| *s < at && at < *e);

        let mut start: Option<Reading> = None;
        let mut close: Option<Reading> = None;
        let mut between = Between::NONE;
        for e in events {
            match e.kind {
                WeightEventKind::WeighIn if printing(e.created_at) => {}
                WeightEventKind::WeighIn => {
                    let r = Reading::of(e);
                    // A weigh-in right after another replaces it: weighing
                    // again fixes a wrong reading.
                    if close.is_some() || between.any {
                        close = Some(r);
                    } else {
                        start = Some(r);
                    }
                }
                kind => {
                    if let Some(c) = close.take() {
                        self.pair(first, start, c, &between);
                        start = Some(c);
                        between = Between::NONE;
                    }
                    between.any = true;
                    if kind == WeightEventKind::Print && e.slot_print.is_some() {
                        // What the slicer said, even when less was left.
                        between.slicer += (-e.delta_g).max(e.slot_grams.unwrap_or_default());
                        let printer = e.printer_id.filter(|_| e.print_owner == Some(self.me));
                        between.printer = match (between.printer, printer) {
                            (PairPrinter::None, Some(id)) => PairPrinter::One(id),
                            (PairPrinter::One(a), Some(b)) if a == b => PairPrinter::One(a),
                            _ => PairPrinter::Mixed,
                        };
                    } else {
                        // Not a print, or a print undone since: no pair across it.
                        between.broken = true;
                    }
                }
            }
        }
        if let Some(c) = close {
            self.pair(first, start, c, &between);
        }
    }

    /// Counts the pair from `start` to `close`, if it says something.
    fn pair(
        &mut self,
        spool: &AccuracyEvent,
        start: Option<Reading>,
        close: Reading,
        between: &Between,
    ) {
        let slicer = between.slicer.round_dp(2);
        let Some(start) = start else {
            return;
        };
        if between.broken || slicer < MIN_SLICER_G || close.at < self.since {
            return;
        }
        let scale = (start.after - close.after).round_dp(2);
        let tare_moved =
            matches!((start.tare, close.tare), (Some(a), Some(b)) if (a - b).abs() >= TARE_SLACK);
        let ratio = scale / slicer;
        if start.clamped || close.clamped || tare_moved || ratio < MIN_RATIO || ratio > MAX_RATIO {
            *self.skipped += 1;
            return;
        }
        let printer_id = match between.printer {
            PairPrinter::One(id) => Some(id),
            _ => None,
        };
        let a = self
            .groups
            .entry((spool.filament_id, printer_id))
            .or_default();
        if a.pairs == 0 {
            a.name = if spool.f_color.is_some() {
                filament_name(
                    spool.f_brand.as_deref(),
                    spool.f_product.as_deref().or(spool.f_material.as_deref()),
                    spool.f_color.as_deref(),
                )
            } else {
                filament_name(spool.f_brand.as_deref(), spool.f_material.as_deref(), None)
            };
            a.color_hex = spool.f_color_hex.clone();
        }
        a.pairs += 1;
        a.weigh_ins.insert(start.id);
        a.weigh_ins.insert(close.id);
        a.slicer_g += slicer;
        a.scale_g += scale;
    }
}

/// `GET /api/stats/slicer-accuracy`: pairs of weigh-ins of your own spools
/// with only prints between them, whose second weigh-in falls in the last
/// `months` months on the clock `tz`. See [`SlicerAccuracy`].
pub async fn slicer_accuracy(
    pool: &Db,
    me: Uuid,
    months: u32,
    tz: FixedOffset,
) -> AppResult<crate::models::SlicerAccuracy> {
    use crate::models::{SlicerAccuracy, SlicerAccuracyRow, SlicerAccuracyTotal};
    let months = months.clamp(1, 120);
    let now = crate::db::now().with_timezone(&tz);
    let since = month_start(now, months - 1).with_timezone(&Utc);
    // Only spools weighed at least twice can hold a pair. A print's line
    // finds its print through the logged slot that points at it; undoing
    // the slot clears that.
    let events: Vec<AccuracyEvent> = pool
        .all(
            q(r#"
        SELECT e.id, e.spool_id, e.kind, e.delta_g, e.weight_after_g, e.gross_reading_g,
               e.created_at, s.spool_count,
               s.filament_id, b.name AS f_brand, mt.code AS f_material,
               f.product_name AS f_product, f.color_name AS f_color, f.color_hex AS f_color_hex,
               ps.print_id AS slot_print, ps.grams AS slot_grams, p.owner_id AS print_owner,
               p.started_at, p.finished_at, p.duration_s, p.printer_id, pr.name AS printer_name
        FROM spool_weight_events e
        JOIN spools s ON s.id = e.spool_id
        JOIN filaments f ON f.id = s.filament_id
        LEFT JOIN brands b ON b.id = f.brand_id
        LEFT JOIN materials mt ON mt.id = f.material_id
        LEFT JOIN print_slots ps ON ps.weight_event_id = e.id AND e.kind = 'print'
                                AND ps.status = 'logged'
        LEFT JOIN prints p ON p.id = ps.print_id
        LEFT JOIN printers pr ON pr.id = p.printer_id
        WHERE s.owner_id = $1
          AND e.spool_id IN (SELECT w.spool_id FROM spool_weight_events w
                             JOIN spools ws ON ws.id = w.spool_id
                             WHERE ws.owner_id = $1 AND w.kind = 'weigh_in'
                             GROUP BY w.spool_id HAVING count(*) > 1)
        ORDER BY e.spool_id, e.created_at, e.id
        "#)
            .bind(me),
        )
        .await?;

    let mut groups: HashMap<(Uuid, Option<Uuid>), AccuracyAcc> = HashMap::new();
    let mut skipped = 0;
    let mut reader = SpoolPairs {
        since,
        me,
        groups: &mut groups,
        skipped: &mut skipped,
    };
    // A line joined to more than one slot is still one line.
    let mut lines: Vec<&AccuracyEvent> = Vec::with_capacity(events.len());
    for e in &events {
        if lines.last().is_none_or(|l| l.id != e.id) {
            lines.push(e);
        }
    }
    for spool in lines.chunk_by(|a, b| a.spool_id == b.spool_id) {
        reader.read(spool);
    }
    // The printer's name, from any of your prints on it.
    let names: HashMap<Uuid, String> = events
        .iter()
        .filter(|e| e.print_owner == Some(me))
        .filter_map(|e| Some((e.printer_id?, e.printer_name.clone()?)))
        .collect();

    let mut out = SlicerAccuracy {
        skipped,
        ..Default::default()
    };
    let mut all_weigh_ins = HashSet::new();
    for ((filament_id, printer_id), a) in groups {
        out.total.pairs += a.pairs;
        out.total.slicer_g += a.slicer_g;
        out.total.scale_g += a.scale_g;
        all_weigh_ins.extend(a.weigh_ins.iter().copied());
        out.rows.push(SlicerAccuracyRow {
            filament_id,
            name: a.name,
            color_hex: a.color_hex,
            printer_id,
            printer_name: printer_id.and_then(|id| names.get(&id).cloned()),
            pairs: a.pairs,
            weigh_ins: a.weigh_ins.len() as i64,
            percent: accuracy_percent(a.slicer_g, a.scale_g),
            slicer_g: a.slicer_g.round_dp(1),
            scale_g: a.scale_g.round_dp(1),
        });
    }
    // The largest difference first, then the most grams, then by name.
    out.rows.sort_by(|a, b| {
        b.percent
            .abs()
            .cmp(&a.percent.abs())
            .then_with(|| b.slicer_g.cmp(&a.slicer_g))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.printer_name.cmp(&b.printer_name))
    });
    out.total = SlicerAccuracyTotal {
        pairs: out.total.pairs,
        weigh_ins: all_weigh_ins.len() as i64,
        percent: (out.total.pairs > 0)
            .then(|| accuracy_percent(out.total.slicer_g, out.total.scale_g)),
        slicer_g: out.total.slicer_g.round_dp(1),
        scale_g: out.total.scale_g.round_dp(1),
    };
    Ok(out)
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
            failure_reason: None,
            project_id: None,
            project_name: None,
            printer_id: None,
            printer_name: None,
            grams: Decimal::from(grams),
            material_code: Some("PLA".into()),
            brand_name: None,
            cost: None,
            currency: None,
        }
    }

    fn other(spool: Uuid, at: DateTime<Utc>, grams: i64, cost: Option<i64>) -> OtherUse {
        OtherUse {
            spool_id: spool,
            created_at: at,
            grams: Decimal::from(grams),
            cost: cost.map(Decimal::from),
            currency: Some("EUR".into()),
            material_code: Some("PETG".into()),
            brand_name: Some("Prusament".into()),
        }
    }

    #[test]
    fn other_use_is_what_a_spool_lost_besides_its_prints() {
        let now = utc(2026, 3, 15, 12).fixed_offset();
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let rows = [
            // Spool a: a quick deduct, then a weigh-in that found 10 g more
            // than Rollcall thought: 40 g went, not 50.
            other(a, utc(2026, 3, 2, 9), 50, Some(5)),
            other(a, utc(2026, 3, 3, 9), -10, Some(-1)),
            // Spool b: weighed in heavier than thought, and nothing else.
            // That isn't use, and doesn't take away from spool a's.
            other(b, utc(2026, 3, 4, 9), -30, Some(-3)),
            // Spool b in February: 20 g.
            other(b, utc(2026, 2, 10, 9), 20, None),
        ];
        let prints = [slot(utc(2026, 3, 10, 12), 100)];
        let s = summarize(&prints, &rows, now, 2, 0);
        assert_eq!(s.totals.grams, Decimal::from(100));
        assert_eq!(s.totals.other_grams, Decimal::from(60));
        assert_eq!(s.totals.other_costs["EUR"], Decimal::from(4));
        let month = |m: &str| s.months.iter().find(|x| x.month == m).unwrap();
        assert_eq!(month("2026-02").other_grams, Decimal::from(20));
        assert_eq!(month("2026-03").other_grams, Decimal::from(40));
        assert_eq!(month("2026-03").grams, Decimal::from(100));
        // Its own share by material and brand, next to the prints'.
        let petg = s.by_material.iter().find(|g| g.name == "PETG").unwrap();
        assert_eq!(
            (petg.grams, petg.other_grams),
            (Decimal::ZERO, Decimal::from(60))
        );
        assert_eq!(petg.prints, 0);
        let pla = s.by_material.iter().find(|g| g.name == "PLA").unwrap();
        assert_eq!(
            (pla.grams, pla.other_grams),
            (Decimal::from(100), Decimal::ZERO)
        );
        assert_eq!(
            s.by_brand
                .iter()
                .find(|g| g.name == "Prusament")
                .unwrap()
                .other_grams,
            Decimal::from(60)
        );
    }

    #[test]
    fn a_print_counts_in_its_month_on_the_accounts_clock() {
        // Printed at 02:00 UTC on 1 March: the evening of 28 February in
        // New York, already March in Berlin.
        let used = [slot(utc(2026, 3, 1, 2), 10), slot(utc(2026, 3, 10, 12), 5)];
        let now = utc(2026, 3, 15, 12);
        let grams = |tz: i32| -> Vec<(String, String)> {
            summarize(&used, &[], now.with_timezone(&clock(tz).unwrap()), 2, 0)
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
