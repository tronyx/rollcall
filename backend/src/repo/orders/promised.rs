//! The filament open orders still need. Worked out each time from what
//! their items' models take when sliced; no spool is set aside for them.

use super::*;
use crate::{
    models::{
        FilamentNeed, OrderFilament, SlicedPlate, SpoolStatus, UncountedItem, UncountedReason,
    },
    repo::{library, queue::material_key, spool_page::color_family},
};
use std::path::Path;

/// The statuses whose items are still to be printed.
const TO_PRINT: &str = "('confirmed', 'printing')";

#[derive(sqlx::FromRow)]
struct Item {
    id: Uuid,
    order_id: Uuid,
    description: String,
    model_id: Option<Uuid>,
    filament_id: Option<Uuid>,
    quantity: i32,
    plates: i32,
    printed_by_hand: i32,
    /// Its product's, when that's of the same model.
    pieces_per_plate: Option<i32>,
    material_code: Option<String>,
    color_hex: Option<String>,
}

/// A filament's name and color, for one with no spools.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Named {
    pub id: Uuid,
    pub name: String,
    pub material_code: String,
    pub color_hex: Option<String>,
}

/// What one plate takes of each filament: type, color and grams.
type Slots = Vec<(Option<String>, Option<String>, Decimal)>;

/// What a plate of the first sliced 3MF takes, averaged over its plates.
/// None when none is sliced.
fn a_plate(files: &[Vec<SlicedPlate>]) -> Option<Slots> {
    let plates: Vec<&SlicedPlate> = files
        .iter()
        .map(|f| f.iter().filter(|p| p.sliced).collect::<Vec<_>>())
        .find(|f| !f.is_empty())?;
    let mut slots: Slots = Vec::new();
    for f in plates.iter().flat_map(|p| &p.filaments) {
        match slots
            .iter_mut()
            .find(|s| s.0 == f.filament_type && s.1 == f.color_hex)
        {
            Some(s) => s.2 += f.grams,
            None => slots.push((f.filament_type.clone(), f.color_hex.clone(), f.grams)),
        }
    }
    slots.retain(|s| s.2 > Decimal::ZERO);
    for s in &mut slots {
        s.2 /= Decimal::from(plates.len());
    }
    (!slots.is_empty()).then_some(slots)
}

/// The grams a plate takes of an item's one chosen filament: of the slot
/// most like it, by material and color, then the biggest.
fn of_filament(slots: &Slots, material: Option<&str>, color: Option<&str>) -> Decimal {
    let material = material.map(material_key);
    let family = color_family(color);
    slots
        .iter()
        .map(|(m, c, grams)| {
            let same = m.as_deref().map(material_key) == material;
            let alike = same && color_family(c.as_deref()) == family;
            (alike, same, *grams)
        })
        .max()
        .map_or(Decimal::ZERO, |best| best.2)
}

struct Need {
    order_id: Uuid,
    item_id: Uuid,
    description: String,
    /// The filament and the grams still to print, or why it can't be told.
    of: Result<(Uuid, Decimal), UncountedReason>,
    /// The model takes other filaments too, which aren't counted.
    more_colors: bool,
}

/// What each item of the orders to be printed still needs, and of `also`,
/// whatever its status. Items with nothing left to print are left out, and
/// ones with neither a model nor a filament, which aren't printed.
async fn needs(pool: &Db, me: Uuid, also: Option<Uuid>) -> AppResult<Vec<Need>> {
    let open = format!(
        "o.owner_id = $1 AND ((o.archived_at IS NULL AND o.status IN {TO_PRINT}) OR o.id = $2)"
    );
    // No order has this id, for when there's no other to add.
    let also = also.unwrap_or_default();
    let items: Vec<Item> = pool
        .all(
            q(format!(
                "SELECT i.id, i.order_id, i.description, i.model_id, i.filament_id, i.quantity, \
                        i.plates, i.printed_by_hand, p.pieces_per_plate, m.code AS material_code, \
                        f.color_hex \
                 FROM order_items i JOIN orders o ON o.id = i.order_id \
                 LEFT JOIN product_options po ON po.id = i.product_option_id \
                 LEFT JOIN products p ON p.id = po.product_id AND p.model_id = i.model_id \
                 LEFT JOIN filaments f ON f.id = i.filament_id \
                 LEFT JOIN materials m ON m.id = f.material_id \
                 WHERE {open} AND (i.model_id IS NOT NULL OR i.filament_id IS NOT NULL) \
                 ORDER BY i.order_id, i.sort_order, i.id"
            ))
            .bind(me)
            .bind(also),
        )
        .await?;
    if items.is_empty() {
        return Ok(vec![]);
    }
    let mut plates_done: HashMap<Uuid, i32> = HashMap::new();
    for (item, plates) in pool
        .all::<(Uuid, i32)>(
            q(format!(
                "SELECT l.item_id, l.pieces FROM order_item_prints l \
                 JOIN order_items i ON i.id = l.item_id JOIN orders o ON o.id = i.order_id \
                 JOIN prints p ON p.id = l.print_id \
                 WHERE {open} AND p.outcome <> 'failed' AND p.awaiting_print = $3"
            ))
            .bind(me)
            .bind(also)
            .bind(false),
        )
        .await?
    {
        *plates_done.entry(item).or_default() += plates;
    }

    let models: Vec<Uuid> = items
        .iter()
        .filter_map(|i| i.model_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut sliced: HashMap<Uuid, Vec<Vec<SlicedPlate>>> = HashMap::new();
    let mut last_pieces: HashMap<Uuid, i32> = HashMap::new();
    if !models.is_empty() {
        let among = |sql: &str| {
            let query = q(sql.replace("{MODELS}", &marks(2, models.len()))).bind(me);
            models.iter().fold(query, |query, m| query.bind(*m))
        };
        for (model, info) in pool
            .all::<(Uuid, String)>(among(
                "SELECT f.model_id, f.print_info FROM model_files f \
                 JOIN models m ON m.id = f.model_id \
                 WHERE m.owner_id = $1 AND f.format = '3mf' AND f.print_info IS NOT NULL \
                   AND f.model_id IN ({MODELS}) \
                 ORDER BY lower(f.original_name), f.id",
            ))
            .await?
        {
            if let Ok(plates) = serde_json::from_str(&info) {
                sliced.entry(model).or_default().push(plates);
            }
        }
        // As the queue has it: what the model's latest print made.
        for (model, pieces) in pool
            .all::<(Uuid, i32)>(among(
                "SELECT model_id, pieces FROM prints \
                 WHERE owner_id = $1 AND pieces IS NOT NULL AND model_id IN ({MODELS}) \
                 ORDER BY coalesce(finished_at, created_at) DESC",
            ))
            .await?
        {
            last_pieces.entry(model).or_insert(pieces);
        }
    }

    let mut out = Vec::new();
    for i in items {
        // Plates still to print, for all its pieces.
        let plates = i64::from(i.plates.max(1));
        let left = i64::from(i.quantity - i.printed_by_hand) * plates
            - i64::from(plates_done.get(&i.id).copied().unwrap_or(0));
        if left <= 0 {
            continue;
        }
        let slots = i
            .model_id
            .and_then(|m| sliced.get(&m))
            .and_then(|f| a_plate(f));
        let of = match (i.model_id, &slots, i.filament_id) {
            (None, _, _) => Err(UncountedReason::NoModel),
            (_, None, _) => Err(UncountedReason::NotSliced),
            (_, _, None) => Err(UncountedReason::NoFilament),
            (Some(model), Some(slots), Some(filament)) => {
                let each = of_filament(slots, i.material_code.as_deref(), i.color_hex.as_deref());
                // A piece of several plates is never one of several on one.
                let pieces = if plates > 1 {
                    1
                } else {
                    i.pieces_per_plate
                        .filter(|n| *n > 1)
                        .or_else(|| last_pieces.get(&model).copied())
                        .unwrap_or(1)
                        .max(1)
                };
                Ok((filament, each * Decimal::from(left) / Decimal::from(pieces)))
            }
        };
        out.push(Need {
            order_id: i.order_id,
            item_id: i.id,
            description: i.description,
            of,
            more_colors: slots.is_some_and(|s| s.len() > 1),
        });
    }
    Ok(out)
}

async fn names(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<HashMap<Uuid, Named>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        brand_name: String,
        material_code: String,
        color_name: String,
        color_hex: Option<String>,
    }
    let query = q(format!(
        "SELECT f.id, b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex \
         FROM filaments f JOIN brands b ON b.id = f.brand_id JOIN materials m ON m.id = f.material_id \
         WHERE f.owner_id = $1 AND f.id IN ({})",
        marks(2, ids.len())
    ))
    .bind(me);
    let rows: Vec<Row> = pool
        .all(ids.iter().fold(query, |query, id| query.bind(*id)))
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.id,
                Named {
                    id: r.id,
                    name: format!("{} {} {}", r.brand_name, r.material_code, r.color_name),
                    material_code: r.material_code,
                    color_hex: r.color_hex,
                },
            )
        })
        .collect())
}

/// The grams of each of the shop's filaments its open orders still need.
/// None while its Shop pages are turned off.
pub async fn promised(pool: &Db, me: Uuid) -> AppResult<Vec<(Named, Decimal)>> {
    if !settings(pool, me).await?.enabled {
        return Ok(vec![]);
    }
    let mut grams: HashMap<Uuid, Decimal> = HashMap::new();
    for n in needs(pool, me, None).await? {
        if let Ok((filament, g)) = n.of {
            *grams.entry(filament).or_default() += g;
        }
    }
    let ids: Vec<Uuid> = grams.keys().copied().collect();
    Ok(names(pool, me, &ids)
        .await?
        .into_values()
        .map(|n| {
            let g = grams[&n.id];
            (n, g)
        })
        .collect())
}

/// The filament an order still needs, beside what's on hand and what the
/// shop's other open orders need. Empty once it's past printing.
pub async fn filament(
    pool: &Db,
    uploads: &Path,
    root: &Path,
    me: Uuid,
    id: Uuid,
) -> AppResult<OrderFilament> {
    let order = get(pool, me, id).await?;
    if !matches!(
        order.status,
        OrderStatus::Quote | OrderStatus::Confirmed | OrderStatus::Printing
    ) {
        return Ok(OrderFilament::default());
    }
    // A 3MF of its models that was never read is read now, and kept.
    let unread: Vec<Uuid> = pool
        .column(
            q("SELECT DISTINCT f.model_id FROM model_files f \
               JOIN models m ON m.id = f.model_id JOIN order_items i ON i.model_id = f.model_id \
               WHERE m.owner_id = $1 AND i.order_id = $2 AND f.format = '3mf' \
                 AND f.print_info IS NULL")
            .bind(me)
            .bind(id),
        )
        .await?;
    for model in unread {
        let model = library::get(pool, me, model).await?;
        library::with_plates(pool, uploads, root, model).await?;
    }

    let mut out = OrderFilament::default();
    let mut here: BTreeMap<Uuid, Decimal> = BTreeMap::new();
    let mut others: HashMap<Uuid, Decimal> = HashMap::new();
    for n in needs(pool, me, Some(id)).await? {
        match n.of {
            Ok((filament, g)) if n.order_id == id => {
                *here.entry(filament).or_default() += g;
                out.more_colors |= n.more_colors;
            }
            Ok((filament, g)) => *others.entry(filament).or_default() += g,
            Err(reason) if n.order_id == id => out.uncounted.push(UncountedItem {
                order_item_id: n.item_id,
                description: n.description,
                reason,
            }),
            Err(_) => {}
        }
    }
    let ids: Vec<Uuid> = here.keys().copied().collect();
    let mut names = names(pool, me, &ids).await?;
    let mut on_hand: HashMap<Uuid, Decimal> = HashMap::new();
    for (filament, status, grams) in pool
        .all::<(Uuid, SpoolStatus, Dec)>(
            q("SELECT filament_id, status, remaining_weight_g FROM spools WHERE owner_id = $1")
                .bind(me),
        )
        .await?
    {
        if !matches!(status, SpoolStatus::Empty | SpoolStatus::Archived) {
            *on_hand.entry(filament).or_default() += grams.0.max(Decimal::ZERO);
        }
    }
    let of = |all: &HashMap<Uuid, Decimal>, f: Uuid| {
        all.get(&f).copied().unwrap_or_default().round_dp(0)
    };
    for (f, needed) in here {
        let Some(n) = names.remove(&f) else { continue };
        let needed_g = needed.round_dp(0);
        let on_hand_g = of(&on_hand, f);
        let other_orders_g = of(&others, f);
        out.filaments.push(FilamentNeed {
            filament_id: f,
            name: n.name,
            color_hex: n.color_hex,
            needed_g,
            on_hand_g,
            other_orders_g,
            short_g: (needed_g + other_orders_g - on_hand_g).max(Decimal::ZERO),
        });
    }
    out.filaments.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SlicedFilament;
    use rust_decimal_macros::dec;

    fn plate(sliced: bool, filaments: &[(&str, &str, Decimal)]) -> SlicedPlate {
        SlicedPlate {
            sliced,
            filaments: filaments
                .iter()
                .map(|(t, c, g)| SlicedFilament {
                    filament_type: Some(t.to_string()),
                    color_hex: Some(c.to_string()),
                    grams: *g,
                })
                .collect(),
            ..SlicedPlate::default()
        }
    }

    #[test]
    fn a_plate_is_the_average_of_the_first_sliced_file() {
        let files = [
            vec![plate(false, &[("PLA", "#000000", dec!(0))])],
            vec![
                plate(true, &[("PLA", "#000000", dec!(30))]),
                plate(true, &[("PLA", "#000000", dec!(10))]),
            ],
            vec![plate(true, &[("PLA", "#000000", dec!(99))])],
        ];
        let slots = a_plate(&files).unwrap();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].2, dec!(20));
        assert!(a_plate(&files[..1]).is_none());
        assert!(a_plate(&[]).is_none());
    }

    #[test]
    fn a_chosen_filament_takes_the_slot_most_like_it() {
        let slots = a_plate(&[vec![plate(
            true,
            &[
                ("PLA", "#000000", dec!(5)),
                ("PLA", "#ff0000", dec!(40)),
                ("PETG", "#ffffff", dec!(70)),
            ],
        )]])
        .unwrap();
        let of = |m, c| of_filament(&slots, Some(m), Some(c));
        assert_eq!(of("PLA", "#0a0a0a"), dec!(5));
        assert_eq!(of("pla", "#00ff00"), dec!(40));
        assert_eq!(of("ABS", "#000000"), dec!(70));
    }
}
