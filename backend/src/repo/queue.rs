//! The print queue: models to print next, in your order, with how many of
//! each. Copies are ticked off by the prints of the model finished since it
//! was queued, and each entry says whether your spools cover what's left.

use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        LibraryModelDetail, NewQueueEntry, QueueEntry, QueueNeed, SlicedPlate, UpdateQueueEntry,
        trim_opt,
    },
    repo::{library, spool_page::color_family},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::{
    collections::{HashMap, hash_map::Entry},
    path::Path,
};
use uuid::Uuid;

/// The most copies one entry asks for.
const MAX_COPIES: i32 = 1000;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    model_id: Uuid,
    model_name: String,
    plate: Option<i32>,
    copies: i32,
    done_by_hand: i32,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
    position: i32,
    note: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct Printed {
    model_id: Uuid,
    at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct Stock {
    material_code: String,
    color_hex: Option<String>,
    #[sqlx(try_from = "crate::db::Dec")]
    grams: Decimal,
}

/// Your queue, top first.
pub async fn list(pool: &Db, uploads: &Path, root: &Path, me: Uuid) -> AppResult<Vec<QueueEntry>> {
    let rows: Vec<Row> = pool
        .all(
            q(r#"
        SELECT q.id, q.model_id, m.name AS model_name, q.plate, q.copies, q.done_by_hand,
               q.printer_id, pr.name AS printer_name, q.position, q.note, q.created_at
        FROM print_queue q
        JOIN models m ON m.id = q.model_id
        LEFT JOIN printers pr ON pr.id = q.printer_id
        WHERE q.owner_id = $1
        ORDER BY q.position, q.created_at, q.id
        "#)
            .bind(me),
        )
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let printed: Vec<Printed> = pool
        .all(
            q(r#"
        SELECT p.model_id, coalesce(p.finished_at, p.created_at) AS at
        FROM prints p
        WHERE p.owner_id = $1 AND p.outcome <> 'failed' AND p.awaiting_print = $2
          AND p.model_id IN (SELECT model_id FROM print_queue WHERE owner_id = $1)
        ORDER BY at
        "#)
            .bind(me)
            .bind(false),
        )
        .await?;
    let stock: Vec<Stock> = pool
        .all(
            q(r#"
        SELECT m.code AS material_code, f.color_hex, s.remaining_weight_g AS grams
        FROM spools s
        JOIN filaments f ON f.id = s.filament_id
        JOIN materials m ON m.id = f.material_id
        WHERE s.owner_id = $1 AND s.status NOT IN ('empty', 'archived')
        "#)
            .bind(me),
        )
        .await?;

    // Each model's 3MF plates and thumbnail, read once.
    let mut models: HashMap<Uuid, LibraryModelDetail> = HashMap::new();
    for r in &rows {
        if let Entry::Vacant(slot) = models.entry(r.model_id) {
            let d = library::get(pool, me, r.model_id).await?;
            slot.insert(library::with_plates(pool, uploads, root, d).await?);
        }
    }

    // Copies done, model by model.
    let mut done: HashMap<Uuid, i32> = HashMap::new();
    let mut by_model: HashMap<Uuid, Vec<&Row>> = HashMap::new();
    for r in &rows {
        by_model.entry(r.model_id).or_default().push(r);
    }
    for (model, entries) in by_model {
        let slots: Vec<Slot> = entries
            .iter()
            .map(|r| Slot {
                since: r.created_at,
                copies: r.copies,
                by_hand: r.done_by_hand,
            })
            .collect();
        let times: Vec<DateTime<Utc>> = printed
            .iter()
            .filter(|p| p.model_id == model)
            .map(|p| p.at)
            .collect();
        for (r, n) in entries.iter().zip(count_done(&slots, &times)) {
            done.insert(r.id, n);
        }
    }

    let mut pool_left: Vec<(String, Option<&'static str>, Decimal)> = stock
        .iter()
        .map(|s| {
            (
                material_key(&s.material_code),
                color_family(s.color_hex.as_deref()),
                s.grams.max(Decimal::ZERO),
            )
        })
        .collect();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let d = &models[&r.model_id];
        let n_done = done.get(&r.id).copied().unwrap_or_default();
        let left = r.copies - n_done;
        let (each, seconds_each) = one_copy(d, r.plate);
        let mut needs = Vec::new();
        for (filament_type, color_hex, grams) in each {
            let grams = grams * Decimal::from(left.max(0));
            if grams <= Decimal::ZERO {
                continue;
            }
            let (in_stock_g, short_g) = take(
                &mut pool_left,
                filament_type.as_deref(),
                color_hex.as_deref(),
                grams,
            );
            needs.push(QueueNeed {
                filament_type,
                color_hex,
                grams: grams.round_dp(1),
                in_stock_g: in_stock_g.round_dp(1),
                short_g: short_g.round_dp(1),
            });
        }
        let covered = (!needs.is_empty()).then(|| needs.iter().all(|n| n.short_g <= Decimal::ZERO));
        out.push(QueueEntry {
            id: r.id,
            model_id: r.model_id,
            model_name: r.model_name,
            thumbnail_url: d.model.thumbnail_url.clone(),
            plate: r.plate,
            copies: r.copies,
            done: n_done,
            done_by_hand: r.done_by_hand,
            printer_id: r.printer_id,
            printer_name: r.printer_name,
            position: r.position,
            note: r.note,
            created_at: r.created_at,
            seconds_each,
            needs,
            covered,
        });
    }
    Ok(out)
}

/// One entry, for answering a change to it.
pub async fn get(
    pool: &Db,
    uploads: &Path,
    root: &Path,
    me: Uuid,
    id: Uuid,
) -> AppResult<QueueEntry> {
    list(pool, uploads, root, me)
        .await?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(AppError::NotFound("queue entry"))
}

/// Adds a model at the bottom of the queue.
pub async fn add(pool: &Db, me: Uuid, body: &NewQueueEntry) -> AppResult<Uuid> {
    library::summary(pool, me, body.model_id).await?;
    let copies = body.copies.unwrap_or(1);
    check(pool, me, body.plate, copies, 0, body.printer_id).await?;
    let id = new_id();
    let at = now();
    pool.run(
        q(r#"
        INSERT INTO print_queue
            (id, owner_id, model_id, plate, copies, printer_id, position, done_by_hand, note,
             created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6,
                (SELECT coalesce(max(x.position), -1) + 1 FROM print_queue x WHERE x.owner_id = $2),
                0, $7, $8, $8)
        "#)
        .bind(id)
        .bind(me)
        .bind(body.model_id)
        .bind(body.plate)
        .bind(copies)
        .bind(body.printer_id)
        .bind(note(body.note.clone())?)
        .bind(at),
    )
    .await?;
    Ok(id)
}

/// Changes an entry's plate, copies, printer, note or copies counted by hand.
pub async fn update(pool: &Db, me: Uuid, id: Uuid, body: &UpdateQueueEntry) -> AppResult<()> {
    check(
        pool,
        me,
        body.plate,
        body.copies,
        body.done_by_hand,
        body.printer_id,
    )
    .await?;
    let n = pool
        .run(
            q(r#"
        UPDATE print_queue
        SET plate = $3, copies = $4, printer_id = $5, note = $6, done_by_hand = $7, updated_at = $8
        WHERE id = $1 AND owner_id = $2
        "#)
            .bind(id)
            .bind(me)
            .bind(body.plate)
            .bind(body.copies)
            .bind(body.printer_id)
            .bind(note(body.note.clone())?)
            .bind(body.done_by_hand)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("queue entry"));
    }
    Ok(())
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM print_queue WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("queue entry"));
    }
    Ok(())
}

/// Puts the queue in this order. Every entry must be listed once.
pub async fn reorder(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<()> {
    let mut mine: Vec<Uuid> = pool
        .column(q("SELECT id FROM print_queue WHERE owner_id = $1").bind(me))
        .await?;
    let mut given = ids.to_vec();
    mine.sort();
    given.sort();
    if mine != given {
        return Err(AppError::BadRequest(
            "list every entry of the queue once".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    for (i, id) in ids.iter().enumerate() {
        tx.run(
            q("UPDATE print_queue SET position = $2 WHERE id = $1 AND owner_id = $3")
                .bind(*id)
                .bind(i32::try_from(i).unwrap_or(i32::MAX))
                .bind(me),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn check(
    pool: &Db,
    me: Uuid,
    plate: Option<i32>,
    copies: i32,
    by_hand: i32,
    printer: Option<Uuid>,
) -> AppResult<()> {
    if !(1..=MAX_COPIES).contains(&copies) {
        return Err(AppError::BadRequest("copies are 1 to 1000".into()));
    }
    if !(0..=copies).contains(&by_hand) {
        return Err(AppError::BadRequest(
            "copies done by hand are 0 up to the copies wanted".into(),
        ));
    }
    if plate.is_some_and(|p| !(1..=1000).contains(&p)) {
        return Err(AppError::BadRequest("plates are numbered from 1".into()));
    }
    if let Some(p) = printer {
        let yours: bool = pool
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM printers WHERE id = $1 AND owner_id = $2)")
                    .bind(p)
                    .bind(me),
            )
            .await?;
        if !yours {
            return Err(AppError::NotFound("printer"));
        }
    }
    Ok(())
}

fn note(n: Option<String>) -> AppResult<Option<String>> {
    let n = trim_opt(n);
    if n.as_ref().is_some_and(|n| n.chars().count() > 500) {
        return Err(AppError::BadRequest(
            "a note is at most 500 characters".into(),
        ));
    }
    Ok(n)
}

/// One entry for counting: queued when, how many, how many counted by hand.
struct Slot {
    since: DateTime<Utc>,
    copies: i32,
    by_hand: i32,
}

/// Copies done for each entry of one model, in queue order. Copies counted
/// by hand come first; then each print (oldest first) ticks off the first
/// entry it was printed after that still wants copies.
fn count_done(entries: &[Slot], printed: &[DateTime<Utc>]) -> Vec<i32> {
    let mut done: Vec<i32> = entries.iter().map(|e| e.by_hand.min(e.copies)).collect();
    for at in printed {
        if let Some(i) = entries
            .iter()
            .enumerate()
            .position(|(i, e)| e.since <= *at && done[i] < e.copies)
        {
            done[i] += 1;
        }
    }
    done
}

/// What one copy takes, by filament type and color, and how long, from the
/// first sliced 3MF of the model that has the plate (or any plate).
#[allow(clippy::type_complexity)]
fn one_copy(
    d: &LibraryModelDetail,
    plate: Option<i32>,
) -> (Vec<(Option<String>, Option<String>, Decimal)>, Option<i64>) {
    let wanted =
        |p: &SlicedPlate| p.sliced && plate.is_none_or(|n| i64::from(p.plate) == i64::from(n));
    let Some(file) = d
        .files
        .iter()
        .find(|f| f.format == "3mf" && f.plates.iter().any(wanted))
    else {
        return (Vec::new(), None);
    };
    let mut each: Vec<(Option<String>, Option<String>, Decimal)> = Vec::new();
    let mut seconds: Option<i64> = None;
    for p in file.plates.iter().filter(|p| wanted(p)) {
        if let Some(s) = p.seconds {
            seconds = Some(seconds.unwrap_or(0) + s);
        }
        for f in &p.filaments {
            match each
                .iter_mut()
                .find(|e| e.0 == f.filament_type && e.1 == f.color_hex)
            {
                Some(e) => e.2 += f.grams,
                None => each.push((f.filament_type.clone(), f.color_hex.clone(), f.grams)),
            }
        }
    }
    (each, seconds)
}

/// A material as both a spool and a 3MF name it: `pla` for "PLA".
fn material_key(m: &str) -> String {
    m.trim().to_uppercase()
}

/// Takes `grams` of a material (and color family, when the 3MF gives a
/// color) from what's left on your spools. Returns what was there before,
/// and how much more it takes than that.
fn take(
    left: &mut [(String, Option<&'static str>, Decimal)],
    filament_type: Option<&str>,
    color: Option<&str>,
    grams: Decimal,
) -> (Decimal, Decimal) {
    let Some(material) = filament_type.map(material_key) else {
        // No material to go by: it can't be checked, so it's short.
        return (Decimal::ZERO, grams);
    };
    let family = color_family(color);
    let fits = |m: &str, f: Option<&str>| m == material && (family.is_none() || f == family);
    let there: Decimal = left.iter().filter(|s| fits(&s.0, s.1)).map(|s| s.2).sum();
    let mut want = grams;
    for s in left.iter_mut().filter(|s| fits(&s.0, s.1)) {
        let t = s.2.min(want);
        s.2 -= t;
        want -= t;
        if want <= Decimal::ZERO {
            break;
        }
    }
    (there, (grams - there).max(Decimal::ZERO))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use rust_decimal_macros::dec;

    fn day(d: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, d, 12, 0, 0).unwrap()
    }

    #[test]
    fn prints_tick_off_the_first_entry_queued_before_them() {
        let entries = [
            Slot {
                since: day(5),
                copies: 2,
                by_hand: 0,
            },
            Slot {
                since: day(1),
                copies: 3,
                by_hand: 1,
            },
        ];
        // Day 2: only the second entry was queued. Days 6-9: the first fills, then the second.
        let printed = [day(2), day(6), day(7), day(8), day(9)];
        assert_eq!(count_done(&entries, &printed), vec![2, 3]);
        // Prints from before anything was queued don't count.
        assert_eq!(
            count_done(&entries, &[day(1) - chrono::Duration::hours(1)]),
            vec![0, 1]
        );
        // Copies by hand never go past the copies wanted.
        let over = [Slot {
            since: day(1),
            copies: 2,
            by_hand: 5,
        }];
        assert_eq!(count_done(&over, &[day(3)]), vec![2]);
    }

    #[test]
    fn needs_come_off_the_spools_in_queue_order() {
        let mut left = vec![
            ("PLA".to_string(), Some("red"), dec!(300)),
            ("PLA".to_string(), Some("blue"), dec!(500)),
            ("PETG".to_string(), Some("black"), dec!(1000)),
        ];
        // Red PLA: 200 of the 300.
        assert_eq!(
            take(&mut left, Some("pla"), Some("#E02020"), dec!(200)),
            (dec!(300), dec!(0))
        );
        // Then 150 more red is 50 short.
        assert_eq!(
            take(&mut left, Some("PLA"), Some("#ff0000"), dec!(150)),
            (dec!(100), dec!(50))
        );
        // Any color of PLA: the blue.
        assert_eq!(
            take(&mut left, Some("PLA"), None, dec!(400)),
            (dec!(500), dec!(0))
        );
        // A material you have none of, or none given.
        assert_eq!(
            take(&mut left, Some("ABS"), None, dec!(10)),
            (dec!(0), dec!(10))
        );
        assert_eq!(take(&mut left, None, None, dec!(10)), (dec!(0), dec!(10)));
    }
}
