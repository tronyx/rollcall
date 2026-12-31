//! The reorder list: filaments with fewer spools left than you keep, and
//! filaments that run out soon at the pace you have been using them, or
//! that your shop's open orders need more of than there is.
//!
//! The pace is grams a day from the weight log: what prints, quick deducts
//! and weigh-ins took over the last 30 and the last 90 days, the recent
//! month counting double. A filament is only suggested by its pace when it
//! was used in the last 30 days, so one you finished and left alone drops
//! off by itself.

use super::{orders, spools};
use crate::{
    db::{Db, Dec, now, q},
    error::{AppError, AppResult},
    models::{SpoolFilter, SpoolStatus},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// The most spools a minimum can ask for.
const MAX_BELOW: i32 = 1000;
/// The most days ahead a filament can be suggested.
const MAX_DAYS_AHEAD: i32 = 365;
/// The two windows the pace is read over, in days.
const RECENT_DAYS: i64 = 30;
const LONG_DAYS: i64 = 90;
/// A filament first used yesterday isn't used up at yesterday's pace: its
/// use is spread over at least this many days.
const MIN_SPAN_DAYS: i64 = 7;

/// A filament to buy again.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Reorder {
    pub filament_id: Uuid,
    /// "Bambu Lab PLA Black".
    pub name: String,
    pub color_hex: Option<String>,
    /// Spools not used up yet, counting a started one.
    pub spools_left: u32,
    /// Keep at least this many; None when it's here only for running out.
    pub reorder_below: Option<i32>,
    /// One of its spools, for opening its page; None when none are left.
    pub spool_id: Option<Uuid>,
    /// Why it's here, one or more of: `count` (fewer spools than you keep),
    /// `days` (runs out soon at the pace it's used) and `orders` (your
    /// shop's open orders need more than there is).
    pub reasons: Vec<&'static str>,
    /// The same in words: "1 of 2 spools left", "about 9 days left at 32 g
    /// a day".
    pub reason: String,
    /// Grams left on the spools not used up.
    pub grams_left: Decimal,
    /// Grams your shop's confirmed and printing orders still need.
    pub promised_g: Decimal,
    /// The pace, when it was used in the last 30 days.
    pub grams_per_day: Option<Decimal>,
    /// Days until it's used up at that pace.
    pub days_left: Option<i64>,
}

/// How long a filament you have been using lasts.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = StockForecast)]
pub struct Forecast {
    pub filament_id: Uuid,
    pub name: String,
    pub material_code: String,
    pub color_hex: Option<String>,
    pub spools_left: u32,
    pub grams_left: Decimal,
    pub grams_per_day: Decimal,
    pub days_left: i64,
    /// Not suggested by its pace: you said you don't buy it again.
    pub skipped: bool,
}

/// How long everything of one material lasts, all colours and brands
/// together: what to go by when you rarely buy the same filament twice.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MaterialForecast {
    pub material_code: String,
    /// Filaments of it with something left.
    pub filaments: usize,
    pub grams_left: Decimal,
    pub grams_per_day: Decimal,
    pub days_left: i64,
    /// It runs out within the days you asked to be warned ahead.
    pub due: bool,
}

/// `GET /api/reorder/outlook`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = ReorderOutlook)]
pub struct Outlook {
    /// Filaments running out within this many days are on the reorder list;
    /// 0 lists none by their pace.
    pub days_ahead: i32,
    /// Soonest used up first.
    pub filaments: Vec<Forecast>,
    pub materials: Vec<MaterialForecast>,
}

/// Grams a day, from what was used in the last 30 and the last 90 days and
/// for how many days the filament has been in use at all. None when it
/// wasn't used in the last 30.
pub fn grams_per_day(used_recent: Decimal, used_long: Decimal, known_days: i64) -> Option<Decimal> {
    if used_recent <= Decimal::ZERO {
        return None;
    }
    let span = known_days.clamp(MIN_SPAN_DAYS, LONG_DAYS);
    let recent = used_recent / Decimal::from(span.min(RECENT_DAYS));
    let long = used_long.max(used_recent) / Decimal::from(span);
    let pace = ((recent * Decimal::TWO + long) / Decimal::from(3)).round_dp(1);
    (pace > Decimal::ZERO).then_some(pace)
}

/// Whole days `grams` last at `pace` grams a day.
pub fn days_left(grams: Decimal, pace: Decimal) -> i64 {
    use rust_decimal::prelude::ToPrimitive;
    if pace <= Decimal::ZERO {
        return i64::MAX;
    }
    (grams.max(Decimal::ZERO) / pace)
        .floor()
        .to_i64()
        .unwrap_or(i64::MAX)
        .min(99_999)
}

/// "about 9 days left at 32 g a day".
fn pace_words(grams_left: Decimal, pace: Decimal, days: i64) -> String {
    let pace = pace.normalize();
    if grams_left <= Decimal::ZERO {
        return format!("used up, at {pace} g a day");
    }
    match days {
        0 => format!("less than a day left at {pace} g a day"),
        1 => format!("about 1 day left at {pace} g a day"),
        n => format!("about {n} days left at {pace} g a day"),
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    reorder_below: i32,
    brand_name: String,
    material_code: String,
    color_name: String,
    color_hex: Option<String>,
}

/// What is known about one filament of yours.
#[derive(Default)]
struct Stock {
    name: String,
    material_code: String,
    color_hex: Option<String>,
    spools_left: u32,
    grams_left: Decimal,
    /// (still in stock, a spool of it).
    any: Option<(bool, Uuid)>,
    /// When the first of its spools was opened, or else added.
    since: Option<DateTime<Utc>>,
    used_recent: Decimal,
    used_long: Decimal,
    promised: Decimal,
}

impl Stock {
    fn pace(&self, at: DateTime<Utc>) -> Option<Decimal> {
        let known = self.since.map_or(LONG_DAYS, |t| (at - t).num_days());
        grams_per_day(self.used_recent, self.used_long, known)
    }
}

/// Everything the lists are made from.
struct Picture {
    at: DateTime<Utc>,
    days_ahead: i32,
    stock: BTreeMap<Uuid, Stock>,
    keep: HashMap<Uuid, i32>,
    skipped: HashSet<Uuid>,
}

async fn picture(pool: &Db, me: Uuid) -> AppResult<Picture> {
    let at = now();
    let days_ahead = days_ahead(pool, me).await?;
    let rows: Vec<Row> = pool
        .all(
            q(r#"
        SELECT f.id, f.reorder_below, b.name AS brand_name, m.code AS material_code,
               f.color_name, f.color_hex
        FROM filaments f
        JOIN brands b ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE f.owner_id = $1 AND f.reorder_below IS NOT NULL
        "#)
            .bind(me),
        )
        .await?;
    let mut stock: BTreeMap<Uuid, Stock> = BTreeMap::new();
    let mut keep = HashMap::new();
    // One you keep some of is listed with none of it left, too.
    for r in rows {
        keep.insert(r.id, r.reorder_below);
        stock.insert(
            r.id,
            Stock {
                name: format!("{} {} {}", r.brand_name, r.material_code, r.color_name),
                material_code: r.material_code,
                color_hex: r.color_hex,
                ..Stock::default()
            },
        );
    }
    let filter = SpoolFilter {
        include_empty: true,
        ..SpoolFilter::default()
    };
    for s in spools::list_spools(pool, me, &filter).await? {
        if s.owner_id != me {
            continue;
        }
        let e = stock.entry(s.filament_id).or_insert_with(|| Stock {
            name: format!("{} {} {}", s.brand_name, s.material_code, s.color_name),
            material_code: s.material_code.clone(),
            color_hex: s.color_hex.clone(),
            ..Stock::default()
        });
        let open = !matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived);
        if open {
            e.spools_left += s.spools_left;
            e.grams_left += s.remaining_weight_g;
        }
        // Link to one still in stock if there is one.
        match e.any {
            Some((true, _)) => {}
            Some((false, _)) if !open => {}
            _ => e.any = Some((open, s.id)),
        }
        let first = s.opened_at.unwrap_or(s.created_at);
        e.since = Some(e.since.map_or(first, |t| t.min(first)));
    }
    // One the orders need is listed with no spool of it, too.
    for (f, grams) in orders::promised(pool, me).await? {
        stock
            .entry(f.id)
            .or_insert_with(|| Stock {
                name: f.name,
                material_code: f.material_code,
                color_hex: f.color_hex,
                ..Stock::default()
            })
            .promised = grams;
    }
    if days_ahead > 0 {
        let recent = at - chrono::Duration::days(RECENT_DAYS);
        // What prints, quick deducts and weigh-ins took; a print that was
        // undone gives its grams back.
        let used: Vec<(Uuid, Dec, DateTime<Utc>)> = pool
            .all(
                q(r#"
            SELECT s.filament_id, e.delta_g, e.created_at
            FROM spool_weight_events e
            JOIN spools s ON s.id = e.spool_id
            WHERE s.owner_id = $1 AND e.created_at >= $2
              AND (e.kind IN ('print', 'quick_adjust', 'weigh_in')
                   OR (e.kind = 'correction' AND e.note LIKE 'Undo print:%'))
            "#)
                .bind(me)
                .bind(at - chrono::Duration::days(LONG_DAYS)),
            )
            .await?;
        for (filament, delta, when) in used {
            let Some(e) = stock.get_mut(&filament) else {
                continue;
            };
            e.used_long -= delta.0;
            if when >= recent {
                e.used_recent -= delta.0;
            }
        }
    }
    let skipped: Vec<Uuid> = pool
        .column(
            q(r#"
        SELECT r.filament_id FROM reorder_skips r
        JOIN filaments f ON f.id = r.filament_id
        WHERE f.owner_id = $1
        "#)
            .bind(me),
        )
        .await?;
    Ok(Picture {
        at,
        days_ahead,
        stock,
        keep,
        skipped: skipped.into_iter().collect(),
    })
}

/// One filament on the list, and how firmly.
struct Entry {
    reorder: Reorder,
    /// It belongs on the list now.
    due: bool,
    /// It ran out of days a little while ago and hasn't been restocked:
    /// still the same thing to tell, not a new one.
    near: bool,
}

fn entries(p: &Picture) -> Vec<Entry> {
    let ahead = i64::from(p.days_ahead);
    // Once told, a filament stays told until it has this many days again,
    // so a pace that wavers isn't told twice.
    let slack = ahead + (ahead / 2).max(7);
    let mut out = Vec::new();
    for (id, s) in &p.stock {
        let below = p.keep.get(id).copied();
        let by_count = below.is_some_and(|b| i64::from(s.spools_left) < i64::from(b));
        let pace = s
            .pace(p.at)
            .filter(|_| p.days_ahead > 0 && !p.skipped.contains(id));
        let days = pace.map(|pace| days_left(s.grams_left, pace));
        let by_days = days.is_some_and(|d| d <= ahead);
        let near = days.is_some_and(|d| d <= slack);
        let promised = s.promised.round_dp(0);
        let grams_left = s.grams_left.round_dp(0);
        let by_orders = promised > grams_left;
        if !by_count && !near && !by_orders {
            continue;
        }
        let mut reasons = Vec::new();
        let mut words = Vec::new();
        if let (true, Some(b)) = (by_count, below) {
            reasons.push("count");
            words.push(format!("{} of {b} spools left", s.spools_left));
        }
        if let (true, Some(pace), Some(days)) = (by_days || !(by_count || by_orders), pace, days) {
            reasons.push("days");
            words.push(pace_words(s.grams_left, pace, days));
        }
        if by_orders {
            reasons.push("orders");
            words.push(format!(
                "orders need {promised} g and {grams_left} g is left"
            ));
        }
        out.push(Entry {
            due: by_count || by_days || by_orders,
            near,
            reorder: Reorder {
                filament_id: *id,
                name: s.name.clone(),
                color_hex: s.color_hex.clone(),
                spools_left: s.spools_left,
                reorder_below: below,
                spool_id: s.any.map(|(_, id)| id),
                reasons,
                reason: words.join(", "),
                grams_left,
                promised_g: promised,
                grams_per_day: pace,
                days_left: days,
            },
        });
    }
    // The soonest used up first; the ones without a pace by how few are left.
    out.sort_by(|a, b| {
        let key = |r: &Reorder| (r.days_left.unwrap_or(i64::MAX), r.spools_left);
        key(&a.reorder)
            .cmp(&key(&b.reorder))
            .then_with(|| a.reorder.name.cmp(&b.reorder.name))
    });
    out
}

/// Your filaments to buy again: fewer spools left than you keep, or used
/// up within the days you asked to be warned ahead.
pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Reorder>> {
    Ok(entries(&picture(pool, me).await?)
        .into_iter()
        .filter(|e| e.due)
        .map(|e| e.reorder)
        .collect())
}

/// The list for notifications: what is due, and what was `told` and has
/// not been restocked since, so each filament is told once.
pub async fn to_tell(pool: &Db, me: Uuid, told: &HashSet<Uuid>) -> AppResult<Vec<Reorder>> {
    Ok(entries(&picture(pool, me).await?)
        .into_iter()
        .filter(|e| e.due || (e.near && told.contains(&e.reorder.filament_id)))
        .map(|e| e.reorder)
        .collect())
}

/// How long the filaments and materials you have been using last.
pub async fn outlook(pool: &Db, me: Uuid) -> AppResult<Outlook> {
    let p = picture(pool, me).await?;
    let ahead = i64::from(p.days_ahead);
    let mut filaments = Vec::new();
    // Everything of one material together: the filaments with something
    // left, and one `Stock` holding the sums.
    let mut by_material: BTreeMap<&str, (usize, Stock)> = BTreeMap::new();
    for (id, s) in &p.stock {
        let (with_stock, all) = by_material.entry(s.material_code.as_str()).or_default();
        if s.grams_left > Decimal::ZERO {
            *with_stock += 1;
        }
        all.grams_left += s.grams_left;
        all.used_recent += s.used_recent.max(Decimal::ZERO);
        all.used_long += s.used_long.max(Decimal::ZERO);
        all.since = match (all.since, s.since) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let Some(pace) = s.pace(p.at) else {
            continue;
        };
        filaments.push(Forecast {
            filament_id: *id,
            name: s.name.clone(),
            material_code: s.material_code.clone(),
            color_hex: s.color_hex.clone(),
            spools_left: s.spools_left,
            grams_left: s.grams_left.round_dp(0),
            grams_per_day: pace,
            days_left: days_left(s.grams_left, pace),
            skipped: p.skipped.contains(id),
        });
    }
    filaments.sort_by(|a, b| a.days_left.cmp(&b.days_left).then(a.name.cmp(&b.name)));
    let mut materials: Vec<MaterialForecast> = by_material
        .into_iter()
        .filter_map(|(code, (filaments, all))| {
            let pace = all.pace(p.at)?;
            let days = days_left(all.grams_left, pace);
            Some(MaterialForecast {
                material_code: code.to_string(),
                filaments,
                grams_left: all.grams_left.round_dp(0),
                grams_per_day: pace,
                days_left: days,
                due: p.days_ahead > 0 && days <= ahead,
            })
        })
        .collect();
    materials.sort_by(|a, b| {
        a.days_left
            .cmp(&b.days_left)
            .then(a.material_code.cmp(&b.material_code))
    });
    Ok(Outlook {
        days_ahead: p.days_ahead,
        filaments,
        materials,
    })
}

/// How many days before a filament runs out it goes on the list; 0 for never.
pub async fn days_ahead(pool: &Db, me: Uuid) -> AppResult<i32> {
    Ok(pool
        .scalar_opt(q("SELECT reorder_days_ahead FROM user_settings WHERE user_id = $1").bind(me))
        .await?
        .unwrap_or(0))
}

pub async fn set_days_ahead(pool: &Db, me: Uuid, days: i32) -> AppResult<i32> {
    if !(0..=MAX_DAYS_AHEAD).contains(&days) {
        return Err(AppError::BadRequest(format!(
            "Warn between 1 and {MAX_DAYS_AHEAD} days ahead, or 0 for never."
        )));
    }
    pool.run(
        q("UPDATE user_settings SET reorder_days_ahead = $2, updated_at = $3 WHERE user_id = $1")
            .bind(me)
            .bind(days)
            .bind(now()),
    )
    .await?;
    Ok(days)
}

async fn require_mine(pool: &Db, me: Uuid, filament_id: Uuid) -> AppResult<()> {
    let mine: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM filaments WHERE id = $1 AND owner_id = $2)")
                .bind(filament_id)
                .bind(me),
        )
        .await?;
    if mine {
        Ok(())
    } else {
        Err(AppError::NotFound("filament"))
    }
}

/// Stops (or starts again) suggesting your filament by its pace. Keeping
/// a number of spools of it still works.
pub async fn set_skipped(pool: &Db, me: Uuid, filament_id: Uuid, skip: bool) -> AppResult<()> {
    require_mine(pool, me, filament_id).await?;
    let mut tx = pool.begin().await?;
    tx.run(q("DELETE FROM reorder_skips WHERE filament_id = $1").bind(filament_id))
        .await?;
    if skip {
        tx.run(
            q("INSERT INTO reorder_skips (filament_id, created_at) VALUES ($1, $2)")
                .bind(filament_id)
                .bind(now()),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Sets how many spools of your filament to keep; None turns it off.
pub async fn set(pool: &Db, me: Uuid, filament_id: Uuid, below: Option<i32>) -> AppResult<()> {
    if let Some(n) = below
        && !(1..=MAX_BELOW).contains(&n)
    {
        return Err(AppError::BadRequest(format!(
            "keep between 1 and {MAX_BELOW} spools, or none"
        )));
    }
    require_mine(pool, me, filament_id).await?;
    pool.run(
        q("UPDATE filaments SET reorder_below = $2 WHERE id = $1")
            .bind(filament_id)
            .bind(below),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn the_pace_leans_on_the_last_month() {
        // 300 g this month, 600 g over three: 10 a day lately, 6.7 overall.
        assert_eq!(grams_per_day(dec!(300), dec!(600), 400), Some(dec!(8.9)));
        // Steady use reads the same over both.
        assert_eq!(grams_per_day(dec!(300), dec!(900), 400), Some(dec!(10)));
        // Not used this month: no pace, however much went before.
        assert_eq!(grams_per_day(dec!(0), dec!(900), 400), None);
        assert_eq!(grams_per_day(dec!(-5), dec!(900), 400), None);
    }

    #[test]
    fn a_new_filament_is_not_read_from_one_day() {
        // 200 g on the day it was opened is spread over a week.
        assert_eq!(grams_per_day(dec!(200), dec!(200), 0), Some(dec!(28.6)));
        // In use for 20 days: over those, not over 30 or 90.
        assert_eq!(grams_per_day(dec!(200), dec!(200), 20), Some(dec!(10)));
        // In use for 60: the month, and the 60 days.
        assert_eq!(grams_per_day(dec!(300), dec!(300), 60), Some(dec!(8.3)));
    }

    #[test]
    fn days_are_whole_and_never_negative() {
        assert_eq!(days_left(dec!(95), dec!(10)), 9);
        assert_eq!(days_left(dec!(0), dec!(10)), 0);
        assert_eq!(days_left(dec!(-3), dec!(10)), 0);
        assert_eq!(days_left(dec!(1000), dec!(0)), i64::MAX);
        assert_eq!(days_left(dec!(1000000000), dec!(0.1)), 99_999);
    }

    #[test]
    fn the_reason_is_in_words() {
        assert_eq!(
            pace_words(dec!(290), dec!(32.0), 9),
            "about 9 days left at 32 g a day"
        );
        assert_eq!(
            pace_words(dec!(30), dec!(32.5), 0),
            "less than a day left at 32.5 g a day"
        );
        assert_eq!(pace_words(dec!(0), dec!(12), 0), "used up, at 12 g a day");
        assert_eq!(
            pace_words(dec!(40), dec!(30), 1),
            "about 1 day left at 30 g a day"
        );
    }
}
