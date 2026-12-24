use super::{contains_pattern, lookups::upsert_brand};
use crate::{
    db::{Db, ilike, new_id, now, q},
    error::{AppError, AppResult},
    models::{Equipment, EquipmentFilter, SaveEquipment, trim_opt},
};
use rust_decimal::Decimal;
use uuid::Uuid;

async fn query(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    f: &EquipmentFilter,
) -> AppResult<Vec<Equipment>> {
    // "none" asks for items with no printer; anything else must be an id.
    let (printer_id, no_printer) = match f.printer.as_deref().map(str::trim) {
        None | Some("") => (None, false),
        Some("none") => (None, true),
        Some(p) => (
            Some(
                Uuid::parse_str(p)
                    .map_err(|_| AppError::BadRequest("printer must be an id or none".into()))?,
            ),
            false,
        ),
    };
    let pattern =
        f.q.as_deref()
            .and_then(|t| contains_pattern(pool.backend(), t));
    let sql = format!(
        r#"
        SELECT e.id, e.category, e.kind, e.name,
               e.brand_id, b.name AS brand_name, e.printer_id, p.name AS printer_name,
               e.model, e.quantity, e.keep_at_least, e.retired,
               e.acquisition, e.acquired_on, e.acquired_from,
               e.price, e.currency, e.discounted, e.discount_note, e.notes,
               e.nozzle_diameter_mm, e.plate_surface, e.nozzle_hardened, e.installed,
               e.created_at, e.updated_at,
               (SELECT ph.id FROM photos ph WHERE ph.equipment_id = e.id
                ORDER BY ph.created_at, ph.id LIMIT 1) AS photo_id
        FROM equipment e
        LEFT JOIN brands b   ON b.id = e.brand_id
        LEFT JOIN printers p ON p.id = e.printer_id
        WHERE e.owner_id = $8
          AND ($1 IS NULL OR e.id = $1)
          AND ($2 IS NULL OR e.category = $2)
          AND ($3 IS NULL OR e.brand_id = $3)
          AND ($4 IS NULL OR e.printer_id = $4)
          AND (NOT $5 OR e.printer_id IS NULL)
          AND ($6 OR $1 IS NOT NULL OR NOT e.retired)
          AND ($7 IS NULL
               OR {} OR {} OR {} OR {} OR {})
        ORDER BY e.retired, e.category, lower(coalesce(e.kind, '')), lower(e.name), e.created_at
        "#,
        ilike(pool.backend(), "e.name", "$7"),
        ilike(pool.backend(), "coalesce(e.kind, '')", "$7"),
        ilike(pool.backend(), "coalesce(e.model, '')", "$7"),
        ilike(pool.backend(), "coalesce(b.name, '')", "$7"),
        ilike(pool.backend(), "coalesce(e.notes, '')", "$7"),
    );
    let rows: Vec<Equipment> = pool
        .all(
            q(sql)
                .bind(id)
                .bind(f.category)
                .bind(f.brand_id)
                .bind(printer_id)
                .bind(no_printer)
                .bind(f.include_retired)
                .bind(pattern)
                .bind(me),
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|mut e| {
            e.photo_url = e.photo_id.map(|p| format!("/api/photos/{p}/file"));
            e.running_low = e.is_running_low();
            e
        })
        .collect())
}

pub async fn list(pool: &Db, me: Uuid, filter: &EquipmentFilter) -> AppResult<Vec<Equipment>> {
    query(pool, me, None, filter).await
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Equipment> {
    query(pool, me, Some(id), &EquipmentFilter::default())
        .await?
        .into_iter()
        .next()
        .ok_or(AppError::NotFound("equipment"))
}

/// Inserts (`id` is None) or replaces an item.
pub async fn save(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    input: SaveEquipment,
) -> AppResult<Equipment> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let currency = input
        .currency
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty());
    let nozzle = input.nozzle_diameter_mm.map(|d| d.round_dp(2));
    if nozzle.is_some_and(|d| d <= Decimal::ZERO || d > Decimal::TEN) {
        return Err(AppError::BadRequest(
            "A nozzle's diameter is more than 0 mm and at most 10 mm.".into(),
        ));
    }
    if input.keep_at_least.is_some_and(|k| k < 1) {
        return Err(AppError::BadRequest(
            "Keep at least is 1 or more. Leave it empty for no minimum.".into(),
        ));
    }
    let surface = trim_opt(input.plate_surface).map(|s| s.chars().take(80).collect::<String>());
    // Only something tied to a printer can be on it.
    let installed = input.installed && input.printer_id.is_some();
    let mut tx = pool.begin().await?;
    if let Some(id) = id {
        let n = tx
            .run(
                q("UPDATE equipment SET updated_at = $3 WHERE id = $1 AND owner_id = $2")
                    .bind(id)
                    .bind(me)
                    .bind(now()),
            )
            .await?;
        if n == 0 {
            return Err(AppError::NotFound("equipment"));
        }
    }
    if let Some(printer) = input.printer_id {
        let mine: bool = tx
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM printers WHERE id = $1 AND owner_id = $2)")
                    .bind(printer)
                    .bind(me),
            )
            .await?;
        if !mine {
            return Err(AppError::NotFound("printer"));
        }
    }
    let brand_id = match trim_opt(input.brand_name) {
        Some(b) => Some(upsert_brand(&mut tx, &b).await?),
        None => None,
    };
    let discount_note = if input.discounted {
        trim_opt(input.discount_note)
    } else {
        None
    };
    let sql = if id.is_some() {
        r#"
        UPDATE equipment SET
            category = $2, kind = $3, name = $4, brand_id = $5, printer_id = $6, model = $7,
            quantity = $8, retired = $9, acquisition = $10, acquired_on = $11,
            acquired_from = $12, price = $13,
            currency = coalesce($14, (SELECT default_currency FROM user_settings WHERE user_id = $18)),
            discounted = $15, discount_note = $16, notes = $17, updated_at = $19,
            nozzle_diameter_mm = $20, plate_surface = $21, installed = $22, nozzle_hardened = $23,
            keep_at_least = $24
        WHERE id = $1 AND owner_id = $18
        "#
    } else {
        r#"
        INSERT INTO equipment (
            id, category, kind, name, brand_id, printer_id, model, quantity, retired,
            acquisition, acquired_on, acquired_from, price, currency, discounted, discount_note,
            notes, owner_id, created_at, updated_at, nozzle_diameter_mm, plate_surface, installed,
            nozzle_hardened, keep_at_least
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
            coalesce($14, (SELECT default_currency FROM user_settings WHERE user_id = $18)),
            $15, $16, $17, $18, $19, $19, $20, $21, $22, $23, $24
        )
        "#
    };
    let saved = id.unwrap_or_else(new_id);
    tx.run(
        q(sql)
            .bind(saved)
            .bind(input.category)
            .bind(trim_opt(input.kind))
            .bind(name)
            .bind(brand_id)
            .bind(input.printer_id)
            .bind(trim_opt(input.model))
            .bind(input.quantity)
            .bind(input.retired)
            .bind(input.acquisition)
            .bind(input.acquired_on)
            .bind(trim_opt(input.acquired_from))
            .bind(input.price)
            .bind(currency)
            .bind(input.discounted)
            .bind(discount_note)
            .bind(trim_opt(input.notes))
            .bind(me)
            .bind(now())
            .bind(nozzle)
            .bind(surface)
            .bind(installed)
            .bind(input.nozzle_hardened)
            .bind(input.keep_at_least),
    )
    .await?;
    // An installed nozzle that says what it is sets the printer's own
    // nozzle fields, so the abrasive warning goes by what is fitted.
    if let (Some(printer), Some(hardened)) = (
        input.printer_id.filter(|_| installed && !input.retired),
        input.nozzle_hardened,
    ) {
        tx.run(
            q("UPDATE printers SET hardened_nozzle = $1, \
               nozzle_diameter_mm = coalesce($2, nozzle_diameter_mm), updated_at = $3 \
               WHERE id = $4 AND owner_id = $5")
            .bind(hardened)
            // The printer's column holds up to 9.99 mm.
            .bind(nozzle.filter(|d| *d < Decimal::TEN))
            .bind(now())
            .bind(printer)
            .bind(me),
        )
        .await?;
    }
    // Wear counts while it's on a printer: note when it goes on and comes off.
    let on = input.printer_id.filter(|_| installed && !input.retired);
    super::wear::sync_install(&mut tx, saved, on, now()).await?;
    tx.commit().await?;
    get(pool, me, saved).await
}

/// "Used one": one fewer, never below 0. Nothing else changes.
pub async fn use_one(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Equipment> {
    let n = pool
        .run(
            q("UPDATE equipment SET \
               quantity = CASE WHEN quantity > 0 THEN quantity - 1 ELSE 0 END, updated_at = $3 \
               WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("equipment"));
    }
    get(pool, me, id).await
}

/// What's running low, for the notifications.
pub async fn running_low(pool: &Db, me: Uuid) -> AppResult<Vec<Equipment>> {
    Ok(list(pool, me, &EquipmentFilter::default())
        .await?
        .into_iter()
        .filter(|e| e.running_low)
        .collect())
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let name: String = tx
        .scalar_opt(
            q("SELECT name FROM equipment WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("equipment"))?;
    // Its replacements stay in the printers' maintenance logs, by name.
    super::maintenance::keep_name(&mut tx, "equipment_id", id, &format!("Replaced {name}")).await?;
    tx.run(q("DELETE FROM equipment WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(())
}
