//! Wear counters: the print hours and grams (the abrasive ones apart) that
//! went through an item while it was on a printer, read from the prints
//! that printer logged between the item's install and its removal. An item
//! can have a "replace after" limit; past it, it's due.

use super::prints::PRINTED_AT;
use crate::{
    db::{Db, Dec, OptDec, Tx, new_id, now, q},
    error::{AppError, AppResult},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// The most a limit can ask for: a hundred years of hours, a hundred tonnes.
const MAX_HOURS: Decimal = Decimal::from_parts(876_000, 0, 0, false, 0);
const MAX_GRAMS: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);

/// One stay of an item on a printer.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = WearPeriod)]
pub struct Period {
    #[serde(skip)]
    pub equipment_id: Uuid,
    pub printer_id: Uuid,
    pub printer_name: String,
    pub installed_at: DateTime<Utc>,
    /// None while it's still on.
    pub removed_at: Option<DateTime<Utc>>,
}

/// What an item has been through, and whether it's due.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Wear {
    pub equipment_id: Uuid,
    #[serde(skip)]
    pub name: String,
    #[serde(skip)]
    pub retired: bool,
    /// Since when it has been on the printer it's on now.
    pub installed_since: Option<DateTime<Utc>>,
    /// The counters start here: when it was last replaced.
    pub reset_at: Option<DateTime<Utc>>,
    pub prints: i64,
    pub hours: Decimal,
    pub grams: Decimal,
    /// Of `grams`, what was abrasive filament.
    pub abrasive_grams: Decimal,
    pub replace_after_hours: Option<Decimal>,
    pub replace_after_g: Option<Decimal>,
    pub replace_after_abrasive_g: Option<Decimal>,
    /// A limit is reached.
    pub due: bool,
    /// Which, in words: "212 of 200 h".
    pub due_reason: Option<String>,
    /// Every stay on a printer, oldest first.
    pub periods: Vec<Period>,
}

/// `PUT /api/equipment/{id}/wear`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveWear {
    pub replace_after_hours: Option<Decimal>,
    pub replace_after_g: Option<Decimal>,
    pub replace_after_abrasive_g: Option<Decimal>,
    /// Since when it has been on its printer, to correct what Rollcall
    /// assumed. Only for an item that's on a printer now.
    #[serde(default)]
    pub installed_since: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct Item {
    id: Uuid,
    name: String,
    retired: bool,
    #[sqlx(try_from = "OptDec")]
    replace_after_hours: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    replace_after_g: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    replace_after_abrasive_g: Option<Decimal>,
    wear_reset_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct Printed {
    id: Uuid,
    printer_id: Uuid,
    printed_at: DateTime<Utc>,
    duration_s: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct Slot {
    print_id: Uuid,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
    filament_type: Option<String>,
    filament_abrasive: Option<bool>,
    material_abrasive: Option<bool>,
}

/// What one print put through the printer.
#[derive(Default, Clone, Copy)]
struct Load {
    grams: Decimal,
    abrasive: Decimal,
}

fn over(value: Decimal, limit: Option<Decimal>, unit: &str) -> Option<String> {
    let limit = limit?;
    (value >= limit).then(|| {
        format!(
            "{} of {} {unit}",
            value.round_dp(0).normalize(),
            limit.normalize()
        )
    })
}

/// Which items `wear` works out.
#[derive(Clone, Copy)]
enum Scope {
    /// Every item that has been on a printer or has a limit.
    All,
    /// This one.
    One(Uuid),
    /// The ones in use with a limit, which can come due.
    Limited,
}

/// The wear of the items `scope` names.
async fn wear(pool: &Db, me: Uuid, scope: Scope) -> AppResult<Vec<Wear>> {
    let only = match scope {
        Scope::One(id) => Some(id),
        _ => None,
    };
    let with_limit = if matches!(scope, Scope::Limited) {
        " AND NOT e.retired AND (e.replace_after_hours IS NOT NULL \
           OR e.replace_after_g IS NOT NULL OR e.replace_after_abrasive_g IS NOT NULL)"
    } else {
        ""
    };
    let items: Vec<Item> = pool
        .all(
            q(format!(
                "SELECT e.id, e.name, e.retired, e.replace_after_hours, e.replace_after_g, \
                        e.replace_after_abrasive_g, e.wear_reset_at \
                 FROM equipment e \
                 WHERE e.owner_id = $1 AND ($2 IS NULL OR e.id = $2){with_limit}"
            ))
            .bind(me)
            .bind(only),
        )
        .await?;
    let periods: Vec<Period> = pool
        .all(
            q(r#"
        SELECT i.equipment_id, i.printer_id, p.name AS printer_name,
               i.installed_at, i.removed_at
        FROM equipment_installs i
        JOIN equipment e ON e.id = i.equipment_id
        JOIN printers p ON p.id = i.printer_id
        WHERE e.owner_id = $1 AND ($2 IS NULL OR e.id = $2)
        ORDER BY i.installed_at, i.id
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    let mut by_item: HashMap<Uuid, Vec<Period>> = HashMap::new();
    for p in periods {
        by_item.entry(p.equipment_id).or_default().push(p);
    }
    // A print counts for an item from its first time on a printer, or from
    // its reset when that's later: only prints since the earliest of those
    // are read, and none when nothing here was ever on a printer.
    let since = items
        .iter()
        .filter_map(|item| {
            let first = by_item.get(&item.id)?.first()?.installed_at;
            Some(item.wear_reset_at.map_or(first, |r| r.max(first)))
        })
        .min();
    let (printed, loads) = match since {
        Some(since) => prints_of(pool, me, since).await?,
        None => (Vec::new(), HashMap::new()),
    };
    let mut out = Vec::new();
    for item in items {
        let periods = by_item.remove(&item.id).unwrap_or_default();
        let limited = item.replace_after_hours.is_some()
            || item.replace_after_g.is_some()
            || item.replace_after_abrasive_g.is_some();
        if periods.is_empty() && !limited && only.is_none() {
            continue;
        }
        let mut prints = 0;
        let mut seconds: i64 = 0;
        let mut load = Load::default();
        for p in &printed {
            let counts = periods.iter().any(|stay| {
                stay.printer_id == p.printer_id
                    && p.printed_at >= stay.installed_at
                    && stay.removed_at.is_none_or(|r| p.printed_at < r)
            }) && item.wear_reset_at.is_none_or(|r| p.printed_at >= r);
            if !counts {
                continue;
            }
            prints += 1;
            seconds += i64::from(p.duration_s.unwrap_or(0).max(0));
            if let Some(l) = loads.get(&p.id) {
                load.grams += l.grams;
                load.abrasive += l.abrasive;
            }
        }
        let hours = (Decimal::from(seconds) / Decimal::from(3600)).round_dp(1);
        let reasons: Vec<String> = [
            over(hours, item.replace_after_hours, "h"),
            over(load.grams, item.replace_after_g, "g"),
            over(load.abrasive, item.replace_after_abrasive_g, "g abrasive"),
        ]
        .into_iter()
        .flatten()
        .collect();
        out.push(Wear {
            equipment_id: item.id,
            name: item.name,
            retired: item.retired,
            installed_since: periods
                .iter()
                .find(|p| p.removed_at.is_none())
                .map(|p| p.installed_at),
            reset_at: item.wear_reset_at,
            prints,
            hours,
            grams: load.grams.round_dp(0),
            abrasive_grams: load.abrasive.round_dp(0),
            replace_after_hours: item.replace_after_hours,
            replace_after_g: item.replace_after_g,
            replace_after_abrasive_g: item.replace_after_abrasive_g,
            due: !reasons.is_empty(),
            due_reason: (!reasons.is_empty()).then(|| reasons.join(", ")),
            periods,
        });
    }
    Ok(out)
}

/// The prints your printers logged since `since`, and the grams each took.
async fn prints_of(
    pool: &Db,
    me: Uuid,
    since: DateTime<Utc>,
) -> AppResult<(Vec<Printed>, HashMap<Uuid, Load>)> {
    let printed: Vec<Printed> = pool
        .all(
            q(format!(
                "SELECT p.id, p.printer_id, {PRINTED_AT} AS printed_at, p.duration_s \
                 FROM prints p \
                 WHERE p.owner_id = $1 AND {PRINTED_AT} >= $2 \
                   AND p.printer_id IS NOT NULL AND NOT p.awaiting_print"
            ))
            .bind(me)
            .bind(since),
        )
        .await?;
    // A slot that was skipped took nothing; one still waiting for its
    // spool went through the nozzle all the same.
    let slots: Vec<Slot> = pool
        .all(
            q(r#"
        SELECT ps.print_id, ps.grams, ps.filament_type,
               f.is_abrasive AS filament_abrasive, m.is_abrasive AS material_abrasive
        FROM print_slots ps
        JOIN prints p ON p.id = ps.print_id
        LEFT JOIN spools s ON s.id = ps.spool_id
        LEFT JOIN filaments f ON f.id = s.filament_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE p.owner_id = $1 AND p.printed_at >= $2
          AND p.printer_id IS NOT NULL AND NOT p.awaiting_print
          AND ps.grams IS NOT NULL AND ps.status <> 'skipped'
        "#)
            .bind(me)
            .bind(since),
        )
        .await?;
    let mut loads: HashMap<Uuid, Load> = HashMap::new();
    for s in slots {
        // The filament's own flag, else its material's; without a spool,
        // what the slicer called the filament.
        let abrasive = s
            .filament_abrasive
            .or(s.material_abrasive)
            .unwrap_or_else(|| {
                s.filament_type
                    .as_deref()
                    .is_some_and(crate::materials::guess_abrasive)
            });
        let l = loads.entry(s.print_id).or_default();
        l.grams += s.grams;
        if abrasive {
            l.abrasive += s.grams;
        }
    }
    Ok((printed, loads))
}

/// The wear of your items that have been on a printer or have a limit.
pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Wear>> {
    wear(pool, me, Scope::All).await
}

/// Your items past a limit, for telling. Reads no prints when no item has one.
pub async fn due(pool: &Db, me: Uuid) -> AppResult<Vec<Wear>> {
    let limited: bool = pool
        .scalar(
            q(r#"
        SELECT EXISTS (SELECT 1 FROM equipment
                       WHERE owner_id = $1 AND NOT retired
                         AND (replace_after_hours IS NOT NULL OR replace_after_g IS NOT NULL
                              OR replace_after_abrasive_g IS NOT NULL))
        "#)
            .bind(me),
        )
        .await?;
    if !limited {
        return Ok(Vec::new());
    }
    Ok(wear(pool, me, Scope::Limited)
        .await?
        .into_iter()
        .filter(|w| w.due && !w.retired)
        .collect())
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Wear> {
    wear(pool, me, Scope::One(id))
        .await?
        .into_iter()
        .next()
        .ok_or(AppError::NotFound("equipment"))
}

fn limit(value: Option<Decimal>, most: Decimal, what: &str) -> AppResult<Option<Decimal>> {
    let value = value.map(|v| v.round_dp(1));
    if value.is_some_and(|v| v <= Decimal::ZERO || v > most) {
        return Err(AppError::BadRequest(format!(
            "The {what} to replace it after is more than 0, or empty for no limit."
        )));
    }
    Ok(value)
}

/// Sets an item's limits, and since when it has been on its printer.
pub async fn save(pool: &Db, me: Uuid, id: Uuid, input: SaveWear) -> AppResult<Wear> {
    let hours = limit(input.replace_after_hours, MAX_HOURS, "hours")?;
    let grams = limit(input.replace_after_g, MAX_GRAMS, "grams")?;
    let abrasive = limit(input.replace_after_abrasive_g, MAX_GRAMS, "abrasive grams")?;
    let at = now();
    if input.installed_since.is_some_and(|t| t > at) {
        return Err(AppError::BadRequest(
            "It can't have gone on the printer in the future.".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    let n = tx
        .run(
            q(r#"
        UPDATE equipment
        SET replace_after_hours = $3, replace_after_g = $4, replace_after_abrasive_g = $5,
            updated_at = $6
        WHERE id = $1 AND owner_id = $2
        "#)
            .bind(id)
            .bind(me)
            .bind(hours)
            .bind(grams)
            .bind(abrasive)
            .bind(at),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("equipment"));
    }
    if let Some(since) = input.installed_since {
        let n = tx
            .run(
                q("UPDATE equipment_installs SET installed_at = $2 \
                   WHERE equipment_id = $1 AND removed_at IS NULL")
                .bind(id)
                .bind(since),
            )
            .await?;
        if n == 0 {
            return Err(AppError::BadRequest(
                "It isn't on a printer now, so there is no date to change.".into(),
            ));
        }
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// The item was replaced: its counters start again from now, and the
/// printer it's on (or for) logs the replacement.
pub async fn reset(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Wear> {
    let at = now();
    let mut tx = pool.begin().await?;
    let n = tx
        .run(
            q("UPDATE equipment SET wear_reset_at = $3, updated_at = $3 \
               WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(at),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("equipment"));
    }
    let on: Option<Uuid> = tx
        .scalar_opt(
            q("SELECT printer_id FROM equipment_installs \
               WHERE equipment_id = $1 AND removed_at IS NULL")
            .bind(id),
        )
        .await?;
    let printer = match on {
        Some(p) => Some(p),
        // A spare for a printer is logged on that printer.
        None => {
            tx.scalar_opt(
                q("SELECT printer_id FROM equipment WHERE id = $1 AND printer_id IS NOT NULL")
                    .bind(id),
            )
            .await?
        }
    };
    if let Some(printer) = printer {
        super::maintenance::log_replaced(&mut tx, me, printer, id, at).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Keeps an item's stays in step with where it is: `on` is the printer it's
/// on now, None when it's a spare, retired or tied to no printer. Call it
/// in the transaction that saves the item.
pub(super) async fn sync_install(
    tx: &mut Tx,
    equipment_id: Uuid,
    on: Option<Uuid>,
    at: DateTime<Utc>,
) -> AppResult<()> {
    let open: Option<(Uuid, Uuid, DateTime<Utc>)> = tx
        .opt(
            q(
                "SELECT id, printer_id, installed_at FROM equipment_installs \
               WHERE equipment_id = $1 AND removed_at IS NULL",
            )
            .bind(equipment_id),
        )
        .await?;
    if let Some((stay, printer, since)) = open {
        if on == Some(printer) {
            return Ok(());
        }
        tx.run(
            q("UPDATE equipment_installs SET removed_at = $2 WHERE id = $1")
                .bind(stay)
                // Never before it went on, whatever date that was given.
                .bind(at.max(since)),
        )
        .await?;
    }
    if let Some(printer) = on {
        tx.run(
            q(
                "INSERT INTO equipment_installs (id, equipment_id, printer_id, installed_at) \
               VALUES ($1, $2, $3, $4)",
            )
            .bind(new_id())
            .bind(equipment_id)
            .bind(printer)
            .bind(at),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn a_limit_is_reached_at_its_value() {
        assert_eq!(over(dec!(199.9), Some(dec!(200)), "h"), None);
        assert_eq!(
            over(dec!(200), Some(dec!(200.0)), "h").as_deref(),
            Some("200 of 200 h")
        );
        assert_eq!(
            over(dec!(1234.4), Some(dec!(1000)), "g abrasive").as_deref(),
            Some("1234 of 1000 g abrasive")
        );
        assert_eq!(over(dec!(5000), None, "g"), None);
    }

    #[test]
    fn limits_are_positive_or_empty() {
        assert_eq!(limit(None, MAX_HOURS, "hours").unwrap(), None);
        assert_eq!(
            limit(Some(dec!(250.04)), MAX_HOURS, "hours").unwrap(),
            Some(dec!(250.0))
        );
        assert!(limit(Some(dec!(0)), MAX_HOURS, "hours").is_err());
        assert!(limit(Some(dec!(-1)), MAX_GRAMS, "grams").is_err());
        assert!(limit(Some(dec!(900000)), MAX_HOURS, "hours").is_err());
    }
}
