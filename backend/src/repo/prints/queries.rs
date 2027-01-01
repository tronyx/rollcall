//! Reading prints: one, a list, or a page, with their slots.

use super::{PRINTED_AT, drop_old_slices, split::in_order};
use crate::{
    db::{Db, OptDec, q},
    error::{AppError, AppResult},
    models::{
        MixedLot, OrderStatus, Print, PrintFailureReason, PrintFilter, PrintOrder, PrintOutcome,
        PrintSlot, PrintSlotStatus, PrintSpool, UsedFilament,
    },
    repo::page::Page,
};
use rust_decimal::Decimal;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Print> {
    let mut found = load(
        pool,
        me,
        &Which {
            id: Some(id),
            ..Which::default()
        },
        1,
    )
    .await?;
    found.pop().ok_or(AppError::NotFound("print"))
}

/// The most prints one page returns.
pub const MAX_PAGE: i64 = 500;
/// How many a page holds when the request doesn't say.
pub const DEFAULT_PAGE: i64 = 50;

/// The newest prints first, without a cursor: for callers inside Rollcall
/// that want only the first page.
pub async fn list(pool: &Db, me: Uuid, f: &PrintFilter) -> AppResult<Vec<Print>> {
    Ok(page(pool, me, f, None).await?.items)
}

/// `GET /api/prints`: a page of your prints, newest first, with the cursor
/// for the next one and how many match in all. The order is when each was
/// printed, then its id, so a cursor is the two of the last print shown.
pub async fn page(
    pool: &Db,
    me: Uuid,
    f: &PrintFilter,
    cursor: Option<&str>,
) -> AppResult<Page<Print>> {
    drop_old_slices(pool, me).await?;
    let limit = crate::repo::page::size(f.limit, DEFAULT_PAGE, MAX_PAGE);
    let after = match cursor.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(crate::repo::page::parse_time_id(c)?),
        None => None,
    };
    let which = Which {
        id: None,
        pending: f.pending,
        project: f.project_id,
        model: f.model_id,
        printers: f.printer_id.clone(),
        no_printer: f.no_printer,
        after,
    };
    // One more than the page, to learn whether another follows.
    let mut items = load(pool, me, &which, limit + 1).await?;
    let more = crate::repo::page::cut(&mut items, limit);
    let next_cursor = match (more, items.last()) {
        (true, Some(last)) => Some(crate::repo::page::time_id(
            last.finished_at.unwrap_or(last.created_at),
            last.id,
        )),
        _ => None,
    };
    let mut count = q(format!(
        "SELECT count(*) FROM prints p WHERE {WHICH}{}",
        which.printer_test(6)
    ))
    .bind(None::<Uuid>)
    .bind(which.pending)
    .bind(me)
    .bind(which.project)
    .bind(which.model);
    for id in &which.printers {
        count = count.bind(*id);
    }
    let total: i64 = pool.scalar(count).await?;
    Ok(Page {
        items,
        next_cursor,
        total: Some(total),
    })
}

#[derive(sqlx::FromRow)]
struct PrintRow {
    id: Uuid,
    name: String,
    slicer: Option<String>,
    printer_preset: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
    started_at: Option<chrono::DateTime<chrono::Utc>>,
    finished_at: Option<chrono::DateTime<chrono::Utc>>,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
    project_id: Option<Uuid>,
    project_name: Option<String>,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    outcome: PrintOutcome,
    failure_reason: Option<PrintFailureReason>,
    failure_note: Option<String>,
    duration_s: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    power_wh: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    power_cost: Option<Decimal>,
    power_currency: Option<String>,
    awaiting_print: bool,
    photo_count: i64,
    pieces: Option<i32>,
    objects: Option<i32>,
    objects_skipped: i32,
    #[sqlx(try_from = "OptDec")]
    skipped_grams: Option<Decimal>,
    skipped_at: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct OrderLink {
    print_id: Uuid,
    order_id: Uuid,
    number: i32,
    status: OrderStatus,
    item_id: Uuid,
    description: String,
}

#[derive(sqlx::FromRow)]
struct SlotJoin {
    print_id: Uuid,
    slot: i16,
    #[sqlx(try_from = "OptDec")]
    grams: Option<Decimal>,
    profile_name: Option<String>,
    filament_type: Option<String>,
    color_hex: Option<String>,
    status: PrintSlotStatus,
    spool_id: Option<Uuid>,
    weight_event_id: Option<i64>,
    printer_slot: Option<i16>,
    printer_slot_label: Option<String>,
    #[sqlx(try_from = "OptDec")]
    estimated_grams: Option<Decimal>,
    split_from: Option<i16>,
    ran_out_at: Option<i16>,
    ran_out_again_at: Option<i16>,
    ran_out_spool_id: Option<Uuid>,
    profile_filament_id: Option<Uuid>,
    label_code: Option<String>,
    spool_filament_id: Option<Uuid>,
    lot_number: Option<String>,
    brand_name: Option<String>,
    material_code: Option<String>,
    product_name: Option<String>,
    color_name: Option<String>,
    spool_color_hex: Option<String>,
    #[sqlx(try_from = "OptDec")]
    remaining_weight_g: Option<Decimal>,
    spool_currency: Option<String>,
    // What the filament was and cost when it was taken.
    used_filament_id: Option<Uuid>,
    used_brand: Option<String>,
    used_material: Option<String>,
    used_color: Option<String>,
    used_hex: Option<String>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
    currency: Option<String>,
}

/// Which prints [`load`] reads.
#[derive(Default)]
struct Which {
    id: Option<Uuid>,
    pending: bool,
    project: Option<Uuid>,
    model: Option<Uuid>,
    /// Only prints done on one of these printers, or (with `no_printer`)
    /// on none.
    printers: Vec<Uuid>,
    no_printer: bool,
    /// Only prints after this one in the list's order: printed before
    /// this time, or at it with a smaller id.
    after: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
}

impl Which {
    /// The printer part of the filter, which [`WHICH`] leaves out because
    /// its length varies: ` AND (...)` with the printer ids bound from
    /// `$first` on, or nothing when every printer is wanted.
    fn printer_test(&self, first: usize) -> String {
        let mut either = Vec::new();
        if !self.printers.is_empty() {
            let marks: Vec<String> = (0..self.printers.len())
                .map(|i| format!("${}", first + i))
                .collect();
            either.push(format!("p.printer_id IN ({})", marks.join(", ")));
        }
        if self.no_printer {
            either.push("p.printer_id IS NULL".to_string());
        }
        if either.is_empty() {
            String::new()
        } else {
            format!(" AND ({})", either.join(" OR "))
        }
    }
}

/// The filter of [`Which`], for the `prints` table as `p`: `$1` the id,
/// `$2` pending, `$3` the owner, `$4` the project, `$5` the model.
const WHICH: &str = r#"
        p.owner_id = $3 AND ($1 IS NULL OR p.id = $1)
          AND ($4 IS NULL OR p.project_id = $4)
          AND ($5 IS NULL OR p.model_id = $5)
          AND (NOT $2 OR (NOT p.awaiting_print
                          AND EXISTS (SELECT 1 FROM print_slots ps
                                      WHERE ps.print_id = p.id AND ps.status = 'pending')))
"#;

async fn load(pool: &Db, me: Uuid, which: &Which, limit: i64) -> AppResult<Vec<Print>> {
    let printers = which.printer_test(9);
    let mut query = q(format!(
        r#"
        SELECT p.id, p.name, p.slicer, p.printer_preset, p.created_at, p.started_at,
               p.finished_at, p.printer_id,
               pr.name AS printer_name, p.project_id, pj.name AS project_name, p.model_id,
               md.name AS model_name, p.outcome, p.failure_reason, p.failure_note,
               p.duration_s, p.power_wh, p.power_cost,
               p.power_currency, p.awaiting_print, p.pieces, p.objects, p.objects_skipped,
               p.skipped_grams, p.skipped_at,
               (SELECT count(*) FROM photos ph WHERE ph.print_id = p.id) AS photo_count
        FROM prints p
        LEFT JOIN printers pr ON pr.id = p.printer_id
        LEFT JOIN projects pj ON pj.id = p.project_id
        LEFT JOIN models md ON md.id = p.model_id
        WHERE {WHICH}{printers}
          AND ($6 IS NULL OR {PRINTED_AT} < $6 OR ({PRINTED_AT} = $6 AND p.id < $7))
        ORDER BY {PRINTED_AT} DESC, p.id DESC
        LIMIT $8
        "#
    ))
    .bind(which.id)
    .bind(which.pending)
    .bind(me)
    .bind(which.project)
    .bind(which.model)
    .bind(which.after.map(|a| a.0))
    .bind(which.after.map(|a| a.1))
    .bind(limit);
    for id in &which.printers {
        query = query.bind(*id);
    }
    let prints: Vec<PrintRow> = pool.all(query).await?;
    if prints.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders: Vec<String> = (0..prints.len()).map(|i| format!("${}", i + 2)).collect();
    let mut query = q(format!(
        r#"
        SELECT ps.print_id, ps.slot, ps.grams, ps.profile_name, ps.filament_type, ps.color_hex,
               ps.status, ps.spool_id, ps.weight_event_id,
               ps.printer_slot, ps.printer_slot_label, ps.estimated_grams,
               ps.split_from, ps.ran_out_at, ps.ran_out_again_at, ps.ran_out_spool_id,
               COALESCE(spc.filament_id, spa.filament_id) AS profile_filament_id,
               s.label_code, s.filament_id AS spool_filament_id, s.lot_number,
               b.name AS brand_name, m.code AS material_code,
               f.product_name, f.color_name, f.color_hex AS spool_color_hex,
               s.remaining_weight_g, s.currency AS spool_currency,
               ps.filament_id AS used_filament_id, ps.brand_name AS used_brand,
               ps.material_code AS used_material, ps.color_name AS used_color,
               ps.spool_color_hex AS used_hex, ps.cost, ps.currency
        FROM print_slots ps
        LEFT JOIN slicer_profiles spc ON spc.name = ps.profile_name AND spc.owner_id = $1
                                     AND spc.color_hex <> '' AND spc.color_hex = ps.color_hex
        LEFT JOIN slicer_profiles spa ON spa.name = ps.profile_name AND spa.owner_id = $1
                                     AND spa.color_hex = ''
        LEFT JOIN spools s    ON s.id = ps.spool_id
        LEFT JOIN filaments f ON f.id = s.filament_id
        LEFT JOIN brands b    ON b.id = f.brand_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE ps.print_id IN ({})
        ORDER BY ps.slot
        "#,
        placeholders.join(", ")
    ))
    .bind(me);
    for p in &prints {
        query = query.bind(p.id);
    }
    let rows: Vec<SlotJoin> = pool.all(query).await?;
    let mut query = q(format!(
        r#"
        SELECT l.print_id, o.id AS order_id, o.number, o.status, i.id AS item_id, i.description
        FROM order_item_prints l
        JOIN order_items i ON i.id = l.item_id
        JOIN orders o ON o.id = i.order_id
        WHERE o.owner_id = $1 AND l.print_id IN ({})
        ORDER BY o.number, i.sort_order, i.id
        "#,
        placeholders.join(", ")
    ))
    .bind(me);
    for p in &prints {
        query = query.bind(p.id);
    }
    let links: Vec<OrderLink> = pool.all(query).await?;
    let mut orders: HashMap<Uuid, Vec<PrintOrder>> = HashMap::new();
    for l in links {
        orders.entry(l.print_id).or_default().push(PrintOrder {
            order_id: l.order_id,
            number: l.number,
            status: l.status,
            item_id: l.item_id,
            description: l.description,
        });
    }
    // A split filament's first part keeps where its spool ran out, for when
    // the split is undone. Until then that is settled.
    let split: HashSet<(Uuid, i16)> = rows
        .iter()
        .filter_map(|r| Some((r.print_id, r.split_from?)))
        .collect();
    let mut slots: HashMap<Uuid, Vec<PrintSlot>> = HashMap::new();
    for r in rows {
        let whole = !split.contains(&(r.print_id, r.slot));
        let offered = whole && r.status == PrintSlotStatus::Pending && r.ran_out_at.is_some();
        // Said with the offer, or on the part it is about.
        let again = offered || (whole && r.split_from.is_some());
        // To the cent for showing; totals add the kept amounts up first.
        let cost = r.cost.map(|c| c.round_dp(2));
        let currency = r.currency.map(|c| c.trim().to_string());
        let spool = match (
            r.spool_filament_id,
            r.brand_name,
            r.material_code,
            r.color_name,
            r.remaining_weight_g,
        ) {
            (
                Some(filament_id),
                Some(brand_name),
                Some(material_code),
                Some(color_name),
                Some(remaining),
            ) => Some(PrintSpool {
                label_code: r.label_code,
                filament_id,
                lot_number: r.lot_number,
                brand_name,
                material_code,
                product_name: r.product_name,
                color_name,
                color_hex: r.spool_color_hex,
                remaining_weight_g: remaining,
                cost,
                currency: currency
                    .clone()
                    .or(r.spool_currency.map(|c| c.trim().to_string()))
                    .unwrap_or_else(|| "USD".into()),
            }),
            _ => None,
        };
        let used = match (r.used_brand, r.used_material, r.used_color) {
            (Some(brand_name), Some(material_code), Some(color_name)) => Some(UsedFilament {
                brand_name,
                material_code,
                color_name,
                color_hex: r.used_hex,
            }),
            _ => None,
        };
        slots.entry(r.print_id).or_default().push(PrintSlot {
            print_id: r.print_id,
            slot: r.slot,
            grams: r.grams,
            profile_name: r.profile_name,
            filament_type: r.filament_type,
            color_hex: r.color_hex,
            status: r.status,
            spool_id: r.spool_id,
            weight_event_id: r.weight_event_id,
            printer_slot: r.printer_slot,
            printer_slot_label: r.printer_slot_label,
            estimated_grams: r.estimated_grams,
            split_from: r.split_from,
            ran_out_at: r.ran_out_at.filter(|_| offered),
            ran_out_again_at: r.ran_out_again_at.filter(|_| again),
            ran_out_spool_id: r.ran_out_spool_id.filter(|_| offered),
            profile_filament_id: r.profile_filament_id,
            spool,
            filament_id: r.used_filament_id,
            used,
            cost,
            currency,
        });
    }
    Ok(prints
        .into_iter()
        .map(|p| {
            let slots = in_order(slots.remove(&p.id).unwrap_or_default());
            let mixed_lot_filaments = mixed_lots(&slots);
            Print {
                mixed_lots: !mixed_lot_filaments.is_empty(),
                mixed_lot_filaments,
                slots,
                orders: orders.remove(&p.id).unwrap_or_default(),
                id: p.id,
                name: p.name,
                slicer: p.slicer,
                printer_preset: p.printer_preset,
                created_at: p.created_at,
                started_at: p.started_at,
                finished_at: p.finished_at,
                awaiting_print: p.awaiting_print,
                printer_id: p.printer_id,
                printer_name: p.printer_name,
                project_id: p.project_id,
                project_name: p.project_name,
                model_id: p.model_id,
                model_name: p.model_name,
                outcome: p.outcome,
                failure_reason: p.failure_reason,
                failure_note: p.failure_note,
                duration_s: p.duration_s,
                power_cost: p.power_cost.map(|c| c.round_dp(2)),
                power_currency: p
                    .power_cost
                    .and(p.power_currency)
                    .map(|c| c.trim().to_string()),
                power_wh: p.power_wh.map(|w| w.round_dp(1)),
                photo_count: p.photo_count,
                pieces: p.pieces,
                objects: p.objects,
                objects_skipped: p.objects_skipped,
                skipped_grams: p.skipped_grams.map(|g| g.round_dp(2)),
                skipped_at: p.skipped_at,
            }
        })
        .collect())
}

/// The filaments a print takes from spools of more than one lot: two of its
/// slots that aren't skipped, on spools of one filament whose lot numbers
/// are both set and differ once trimmed and compared without case.
fn mixed_lots(slots: &[PrintSlot]) -> Vec<MixedLot> {
    let mut found: Vec<MixedLot> = Vec::new();
    for s in slots {
        if s.status == PrintSlotStatus::Skipped {
            continue;
        }
        let Some(spool) = &s.spool else { continue };
        let Some(lot) = spool
            .lot_number
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        else {
            continue;
        };
        let i = match found
            .iter()
            .position(|m| m.filament_id == spool.filament_id)
        {
            Some(i) => i,
            None => {
                found.push(MixedLot {
                    filament_id: spool.filament_id,
                    name: filament_name(spool),
                    lots: Vec::new(),
                });
                found.len() - 1
            }
        };
        let lots = &mut found[i].lots;
        if !lots.iter().any(|l| l.to_lowercase() == lot.to_lowercase()) {
            lots.push(lot.to_string());
        }
    }
    found.retain(|m| m.lots.len() > 1);
    found
}

/// "Bambu Lab PLA Basic · Black": the brand, then the product if it names
/// the material, else the material and the product, then the color. The
/// same as the web app's spool label, without the label code.
fn filament_name(s: &PrintSpool) -> String {
    let product = s.product_name.as_deref().map(str::trim).unwrap_or("");
    let what = if product.is_empty() {
        s.material_code.clone()
    } else if names_material(product, &s.material_code) {
        product.to_string()
    } else {
        format!("{} {product}", s.material_code)
    };
    format!("{} {what} · {}", s.brand_name, s.color_name)
}

/// Whether a product name has the material as a word of its own: "PETG HF" has PETG.
fn names_material(product: &str, code: &str) -> bool {
    let (product, code) = (product.to_lowercase(), code.to_lowercase());
    if code.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
    product.match_indices(&code).any(|(i, _)| {
        edge(product[..i].chars().next_back()) && edge(product[i + code.len()..].chars().next())
    })
}
