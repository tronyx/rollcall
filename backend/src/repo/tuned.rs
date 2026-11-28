use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{SaveTunedSettings, TunedSettings, trim_opt},
};
use uuid::Uuid;

/// The settings for one filament: the any-printer row first, then by printer name.
pub async fn list_for_filament(
    pool: &Db,
    me: Uuid,
    filament_id: Uuid,
) -> AppResult<Vec<TunedSettings>> {
    // A filament you can't see is a 404, not an empty list.
    super::filaments::access(pool, me, filament_id).await?;
    Ok(pool
        .all(
            q(r#"
        SELECT t.id, t.filament_id, t.printer_id, p.name AS printer_name,
               t.nozzle_temp_c, t.first_layer_nozzle_temp_c, t.bed_temp_c, t.print_speed_mm_s,
               t.max_volumetric_speed_mm3_s, t.flow_ratio, t.pressure_advance,
               t.retraction_length_mm, t.retraction_speed_mm_s, t.fan_speed_pct,
               t.drying_temp_c, t.drying_time_min, t.notes, t.verified_at, t.updated_at
        FROM tuned_settings t
        LEFT JOIN printers p ON p.id = t.printer_id
        WHERE t.filament_id = $1
        ORDER BY CASE WHEN t.printer_id IS NULL THEN 0 ELSE 1 END,
                 CASE WHEN p.is_default THEN 0 ELSE 1 END, lower(p.name)
        "#)
            .bind(filament_id),
        )
        .await?)
}

/// Creates or replaces the row for (filament, printer). An unknown filament
/// is a 404, and so is a printer that isn't yours.
pub async fn save(
    pool: &Db,
    me: Uuid,
    filament_id: Uuid,
    input: SaveTunedSettings,
) -> AppResult<TunedSettings> {
    super::filaments::require_owner(pool, me, filament_id).await?;
    if let Some(printer) = input.printer_id {
        let mine: bool = pool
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
    let notes = trim_opt(input.notes);
    let at = now();
    let mut tx = pool.begin().await?;
    // Lock the filament row so two saves of the same pair can't both insert.
    tx.run(q("UPDATE filaments SET updated_at = updated_at WHERE id = $1").bind(filament_id))
        .await?;
    let existing: Option<Uuid> = tx
        .scalar_opt(
            q(r#"
        SELECT id FROM tuned_settings
        WHERE filament_id = $1 AND (printer_id = $2 OR ($2 IS NULL AND printer_id IS NULL))
        "#)
            .bind(filament_id)
            .bind(input.printer_id),
        )
        .await?;
    let id = existing.unwrap_or_else(new_id);
    let sql = if existing.is_some() {
        r#"
        UPDATE tuned_settings SET
            printer_id = $2, nozzle_temp_c = $3, first_layer_nozzle_temp_c = $4, bed_temp_c = $5,
            print_speed_mm_s = $6, max_volumetric_speed_mm3_s = $7, flow_ratio = $8,
            pressure_advance = $9, retraction_length_mm = $10, retraction_speed_mm_s = $11,
            fan_speed_pct = $12, drying_temp_c = $13, drying_time_min = $14, notes = $15,
            verified_at = CASE WHEN $16 THEN coalesce(verified_at, $17) END,
            updated_at = $17
        WHERE id = $18 AND filament_id = $1
        "#
    } else {
        r#"
        INSERT INTO tuned_settings (
            filament_id, printer_id, nozzle_temp_c, first_layer_nozzle_temp_c, bed_temp_c,
            print_speed_mm_s, max_volumetric_speed_mm3_s, flow_ratio, pressure_advance,
            retraction_length_mm, retraction_speed_mm_s, fan_speed_pct, drying_temp_c,
            drying_time_min, notes, verified_at, created_at, updated_at, id
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                CASE WHEN $16 THEN $17 END, $17, $17, $18)
        "#
    };
    tx.run(
        q(sql)
            .bind(filament_id)
            .bind(input.printer_id)
            .bind(input.nozzle_temp_c)
            .bind(input.first_layer_nozzle_temp_c)
            .bind(input.bed_temp_c)
            .bind(input.print_speed_mm_s)
            .bind(input.max_volumetric_speed_mm3_s)
            .bind(input.flow_ratio)
            .bind(input.pressure_advance)
            .bind(input.retraction_length_mm)
            .bind(input.retraction_speed_mm_s)
            .bind(input.fan_speed_pct)
            .bind(input.drying_temp_c)
            .bind(input.drying_time_min)
            .bind(notes)
            .bind(input.verified)
            .bind(at)
            .bind(id),
    )
    .await?;
    tx.commit().await?;
    list_for_filament(pool, me, filament_id)
        .await?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or(AppError::NotFound("tuned settings"))
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q(r#"
        DELETE FROM tuned_settings
        WHERE id = $1 AND EXISTS (SELECT 1 FROM filaments f
                                  WHERE f.id = tuned_settings.filament_id AND f.owner_id = $2)
        "#)
            .bind(id)
            .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("tuned settings"));
    }
    Ok(())
}
