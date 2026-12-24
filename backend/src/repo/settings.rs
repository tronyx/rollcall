use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{AppSettings, LoadedSpool, NewPrinter, Printer, ToolNozzle, trim_opt},
};
use rust_decimal::Decimal;
use uuid::Uuid;

const PRINTER_COLUMNS: &str = "id, name, model, nozzle_diameter_mm, is_default, notes, hardened_nozzle, power_w, \
     filament_slots, build_x_mm, build_y_mm, build_z_mm";

/// The most one tap of a quick-deduct button takes.
const MAX_QUICK_DEDUCT_G: Decimal = Decimal::from_parts(5000, 0, 0, false, 0);

/// The months a spool may go unchecked before it's flagged, to pick from.
const STOCKTAKE_MONTHS: [i32; 3] = [3, 6, 12];

/// After how many months your spools not checked are flagged; None for never.
pub async fn stocktake_months(pool: &Db, me: Uuid) -> AppResult<Option<i32>> {
    Ok(pool
        .scalar_opt::<Option<i32>>(
            q("SELECT stocktake_flag_months FROM user_settings WHERE user_id = $1").bind(me),
        )
        .await?
        .flatten())
}

pub async fn get_settings(pool: &Db, me: Uuid) -> AppResult<AppSettings> {
    Ok(pool
        .one(
            q(
                "SELECT low_stock_threshold_g, default_currency, electricity_rate, \
                        humidity_alert_pct, quick_deduct_1_g, quick_deduct_2_g, \
                        share_filaments, stocktake_flag_months \
               FROM user_settings WHERE user_id = $1",
            )
            .bind(me),
        )
        .await?)
}

pub async fn update_settings(
    pool: &Db,
    me: Uuid,
    mut input: AppSettings,
) -> AppResult<AppSettings> {
    // As billed, to five decimal places (0.10263 per kWh), with one to spare.
    input.electricity_rate = input.electricity_rate.map(|r| r.round_dp(6));
    if input.electricity_rate.is_some_and(|r| r < Decimal::ZERO) {
        return Err(AppError::BadRequest(
            "the electricity rate can't be negative".into(),
        ));
    }
    input.humidity_alert_pct = input.humidity_alert_pct.map(|p| p.round_dp(1));
    if input
        .humidity_alert_pct
        .is_some_and(|p| p < Decimal::ZERO || p > Decimal::ONE_HUNDRED)
    {
        return Err(AppError::BadRequest(
            "the humidity to be told about is 0 to 100 percent".into(),
        ));
    }
    // To a tenth of a gram, and no more than a large spool holds.
    for amount in [&mut input.quick_deduct_1_g, &mut input.quick_deduct_2_g] {
        *amount = amount.map(|g| g.round_dp(1));
        if amount.is_some_and(|g| g <= Decimal::ZERO || g > MAX_QUICK_DEDUCT_G) {
            return Err(AppError::BadRequest(format!(
                "A quick amount is more than 0 g and at most {MAX_QUICK_DEDUCT_G} g."
            )));
        }
    }
    if let Some(Some(months)) = input.stocktake_flag_months
        && !STOCKTAKE_MONTHS.contains(&months)
    {
        return Err(AppError::BadRequest(
            "Spools not checked are flagged after 3, 6 or 12 months, or never (null).".into(),
        ));
    }
    pool.run(
        q(r#"
        UPDATE user_settings SET low_stock_threshold_g = $2, default_currency = $3, updated_at = $4,
                                 electricity_rate = $5, humidity_alert_pct = $6,
                                 quick_deduct_1_g = coalesce($7, quick_deduct_1_g),
                                 quick_deduct_2_g = coalesce($8, quick_deduct_2_g),
                                 share_filaments = coalesce($9, share_filaments),
                                 stocktake_flag_months = CASE WHEN $10 THEN $11
                                                              ELSE stocktake_flag_months END
        WHERE user_id = $1
        "#)
        .bind(me)
        .bind(input.low_stock_threshold_g)
        .bind(input.default_currency.trim().to_uppercase())
        .bind(now())
        .bind(input.electricity_rate)
        .bind(input.humidity_alert_pct)
        .bind(input.quick_deduct_1_g)
        .bind(input.quick_deduct_2_g)
        .bind(input.share_filaments)
        .bind(input.stocktake_flag_months.is_some())
        .bind(input.stocktake_flag_months.flatten()),
    )
    .await?;
    if input.electricity_rate.is_some() {
        // Prints that couldn't be priced for want of a rate can be now.
        // Ones already priced keep the rate they were priced at.
        super::snapshots::fill_power(pool, super::snapshots::Prints::Of(me)).await?;
    }
    get_settings(pool, me).await
}

pub async fn list_printers(pool: &Db, me: Uuid) -> AppResult<Vec<Printer>> {
    let mut printers: Vec<Printer> = pool
        .all(
            q(format!(
                "SELECT {PRINTER_COLUMNS} FROM printers WHERE owner_id = $1 \
                 ORDER BY is_default DESC, lower(name)"
            ))
            .bind(me),
        )
        .await?;
    // The nozzles of the tools after the first, in one read.
    let extra: Vec<(Uuid, i16, crate::db::Dec)> = pool
        .all(
            q(
                "SELECT n.printer_id, n.tool, n.diameter_mm FROM printer_nozzles n \
               JOIN printers p ON p.id = n.printer_id WHERE p.owner_id = $1 \
               ORDER BY n.printer_id, n.tool",
            )
            .bind(me),
        )
        .await?;
    for (printer_id, tool, diameter) in extra {
        if let Some(p) = printers.iter_mut().find(|p| p.id == printer_id) {
            p.extra_nozzles.push(ToolNozzle {
                tool,
                diameter_mm: diameter.into(),
            });
        }
    }
    // The spools in their slots, in one read.
    #[derive(sqlx::FromRow)]
    struct Loaded {
        printer_id: Uuid,
        slot: i16,
        spool_id: Uuid,
        brand: String,
        material: String,
        color: String,
        color_hex: Option<String>,
    }
    let loaded: Vec<Loaded> = pool
        .all(
            q(
                "SELECT ps.printer_id, ps.slot, s.id AS spool_id, b.name AS brand, \
                      m.code AS material, f.color_name AS color, f.color_hex \
               FROM printer_slots ps JOIN printers p ON p.id = ps.printer_id \
               JOIN spools s ON s.id = ps.spool_id JOIN filaments f ON f.id = s.filament_id \
               JOIN brands b ON b.id = f.brand_id JOIN materials m ON m.id = f.material_id \
               WHERE p.owner_id = $1 ORDER BY ps.printer_id, ps.slot",
            )
            .bind(me),
        )
        .await?;
    for l in loaded {
        if let Some(p) = printers.iter_mut().find(|p| p.id == l.printer_id) {
            p.loaded.push(LoadedSpool {
                slot: l.slot,
                spool_id: l.spool_id,
                name: format!("{} {} {}", l.brand, l.material, l.color),
                color_hex: l.color_hex.map(|h| h.trim().to_string()),
            });
        }
    }
    let mut pictures =
        super::photos::machine_photo_urls(pool, me, super::photos::Machine::Printer).await?;
    for p in &mut printers {
        p.photo_url = pictures.remove(&p.id);
    }
    Ok(printers)
}

/// The nozzles of tools 1 and up as given, checked: each tool once, a
/// diameter a nozzle can have.
fn checked_nozzles(nozzles: Vec<ToolNozzle>) -> AppResult<Vec<ToolNozzle>> {
    let mut out: Vec<ToolNozzle> = Vec::new();
    for n in nozzles {
        if !(1..=15).contains(&n.tool) {
            return Err(AppError::BadRequest(
                "extra_nozzles are for tools 1 to 15; tool 0 is nozzle_diameter_mm".into(),
            ));
        }
        if n.diameter_mm <= Decimal::ZERO || n.diameter_mm >= Decimal::TEN {
            return Err(AppError::BadRequest(
                "a nozzle's diameter is in millimeters, like 0.4".into(),
            ));
        }
        if out.iter().any(|o| o.tool == n.tool) {
            return Err(AppError::BadRequest(format!(
                "tool T{} has two nozzles",
                n.tool
            )));
        }
        out.push(ToolNozzle {
            tool: n.tool,
            diameter_mm: n.diameter_mm.round_dp(2),
        });
    }
    out.sort_by_key(|n| n.tool);
    Ok(out)
}

/// Makes one account's changes of a kind go in one at a time: a transaction
/// that starts with this writes the account's settings row, which holds a
/// row lock (PostgreSQL, MySQL) or the write lock (SQLite) until it ends.
/// New prints use it so the same upload can't land twice, and printers so
/// only one is the default.
pub(super) async fn lock_account(tx: &mut Tx, me: Uuid) -> AppResult<()> {
    tx.run(
        q("UPDATE user_settings SET updated_at = $2 WHERE user_id = $1")
            .bind(me)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// Inserts (`id` is None) or replaces a printer. Making it the default
/// clears the flag on the others in the same transaction; MySQL has no
/// index to keep it to one, so two saves at once take turns.
pub async fn save_printer(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    input: NewPrinter,
) -> AppResult<Printer> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let model = trim_opt(input.model);
    let notes = trim_opt(input.notes);
    let power_w = input.power_w.filter(|w| *w > 0);
    if power_w.is_some_and(|w| w > 100_000) {
        return Err(AppError::BadRequest(
            "that's more watts than a printer draws".into(),
        ));
    }
    let extra_nozzles = input.extra_nozzles.map(checked_nozzles).transpose()?;
    if input.filament_slots.is_some_and(|n| !(1..=32).contains(&n)) {
        return Err(AppError::BadRequest(
            "a printer has 1 to 32 filament slots".into(),
        ));
    }
    let build = [input.build_x_mm, input.build_y_mm, input.build_z_mm];
    if !(build.iter().all(Option::is_none)
        || build
            .iter()
            .all(|v| v.is_some_and(|v| (1..=10_000).contains(&v))))
    {
        return Err(AppError::BadRequest(
            "give the build volume's width, depth and height, each 1 to 10000 mm".into(),
        ));
    }
    let at = now();
    let mut tx = pool.begin().await?;
    if input.is_default {
        lock_account(&mut tx, me).await?;
        tx.run(
            q(r#"
            UPDATE printers SET is_default = false, updated_at = $3
            WHERE is_default AND owner_id = $2 AND ($1 IS NULL OR id <> $1)
            "#)
            .bind(id)
            .bind(me)
            .bind(at),
        )
        .await?;
    }
    let id = match id {
        None => {
            let id = new_id();
            tx.run(
                q(r#"
                INSERT INTO printers
                    (id, owner_id, name, model, nozzle_diameter_mm, is_default, notes,
                     created_at, updated_at, hardened_nozzle, power_w, filament_slots,
                     build_x_mm, build_y_mm, build_z_mm)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9, $10, $11, $12, $13, $14)
                "#)
                .bind(id)
                .bind(me)
                .bind(&name)
                .bind(&model)
                .bind(input.nozzle_diameter_mm)
                .bind(input.is_default)
                .bind(&notes)
                .bind(at)
                .bind(input.hardened_nozzle)
                .bind(power_w)
                .bind(input.filament_slots)
                .bind(build[0])
                .bind(build[1])
                .bind(build[2]),
            )
            .await?;
            id
        }
        Some(id) => {
            let n = tx
                .run(
                    q(r#"
            UPDATE printers
            SET name = $2, model = $3, nozzle_diameter_mm = $4, is_default = $5, notes = $6,
                updated_at = $8, hardened_nozzle = $9, power_w = $10, filament_slots = $11,
                build_x_mm = $12, build_y_mm = $13, build_z_mm = $14
            WHERE id = $1 AND owner_id = $7
            "#)
                    .bind(id)
                    .bind(&name)
                    .bind(&model)
                    .bind(input.nozzle_diameter_mm)
                    .bind(input.is_default)
                    .bind(&notes)
                    .bind(me)
                    .bind(at)
                    .bind(input.hardened_nozzle)
                    .bind(power_w)
                    .bind(input.filament_slots)
                    .bind(build[0])
                    .bind(build[1])
                    .bind(build[2]),
                )
                .await?;
            if n == 0 {
                return Err(AppError::NotFound("printer"));
            }
            id
        }
    };
    if let Some(nozzles) = &extra_nozzles {
        tx.run(q("DELETE FROM printer_nozzles WHERE printer_id = $1").bind(id))
            .await?;
        for n in nozzles {
            tx.run(
                q(
                    "INSERT INTO printer_nozzles (printer_id, tool, diameter_mm) \
                   VALUES ($1, $2, $3)",
                )
                .bind(id)
                .bind(n.tool)
                .bind(n.diameter_mm),
            )
            .await?;
        }
    }
    let mut printer: Printer = tx
        .one(
            q(format!(
                "SELECT {PRINTER_COLUMNS} FROM printers WHERE id = $1"
            ))
            .bind(id),
        )
        .await?;
    printer.extra_nozzles = tx
        .all(
            q("SELECT tool, diameter_mm FROM printer_nozzles WHERE printer_id = $1 ORDER BY tool")
                .bind(id),
        )
        .await?;
    tx.commit().await?;
    printer.photo_url =
        super::photos::machine_photo_url(pool, super::photos::Machine::Printer, id).await?;
    if power_w.is_some() {
        // Prints that couldn't be priced for want of the printer's watts
        // can be now. Ones already priced keep the watts they were priced at.
        super::snapshots::fill_power(pool, super::snapshots::Prints::Of(me)).await?;
    }
    Ok(printer)
}

/// Deletes your printer and gives back its picture's file names, for the
/// caller to remove.
pub async fn delete_printer(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<String>> {
    super::photos::delete_machine(pool, me, super::photos::Machine::Printer, id).await
}

/// Whether AI assistants may change things for this account (off by default).
pub async fn mcp_write(pool: &Db, me: Uuid) -> AppResult<bool> {
    Ok(pool
        .scalar_opt::<bool>(q("SELECT mcp_write FROM user_settings WHERE user_id = $1").bind(me))
        .await?
        .unwrap_or(false))
}

pub async fn set_mcp_write(pool: &Db, me: Uuid, write: bool) -> AppResult<()> {
    pool.run(
        q("UPDATE user_settings SET mcp_write = $1, updated_at = $2 WHERE user_id = $3")
            .bind(write)
            .bind(now())
            .bind(me),
    )
    .await?;
    Ok(())
}
