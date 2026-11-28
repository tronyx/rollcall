use super::{
    lookups::{material_id_by_code, upsert_brand},
    spool_access,
};
use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{Access, Filament, NewFilament, SpecSource},
};
use uuid::Uuid;

/// Lists your filaments, or fetches one when `id` is given: yours, or one
/// with a spool you can see.
async fn query_filaments(pool: &Db, me: Uuid, id: Option<Uuid>) -> AppResult<Vec<Filament>> {
    let sql = format!(
        r#"
        SELECT f.id, f.brand_id, b.name AS brand_name, f.material_id, m.code AS material_code,
               f.product_name, f.color_name, f.color_hex, f.color_hex_secondary, f.diameter_mm,
               f.nominal_weight_g, f.typical_tare_g,
               f.nozzle_temp_min_c, f.nozzle_temp_max_c, f.bed_temp_min_c, f.bed_temp_max_c,
               f.print_speed_min_mm_s, f.print_speed_max_mm_s, f.drying_temp_c, f.drying_time_min,
               f.density_g_cm3, f.td_value, f.source_url, f.image_url,
               f.spec_source, f.scraped_at, f.created_at, f.updated_at
        FROM filaments f
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE ($1 IS NULL AND f.owner_id = $2)
           OR (f.id = $1 AND (f.owner_id = $2 OR EXISTS (
                SELECT 1 FROM spools s WHERE s.filament_id = f.id
                  AND {} IS NOT NULL)))
        ORDER BY lower(b.name), m.code, lower(f.color_name)
        "#,
        spool_access("s.owner_id", "s.location_id", "$2")
    );
    Ok(pool.all(q(sql).bind(id).bind(me)).await?)
}

pub async fn list_filaments(pool: &Db, me: Uuid) -> AppResult<Vec<Filament>> {
    query_filaments(pool, me, None).await
}

pub async fn get_filament(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Filament> {
    query_filaments(pool, me, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or(AppError::NotFound("filament"))
}

/// `Owner` for your filament, `View` for one with a spool you can see.
pub async fn access(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Access> {
    let owner: Option<Option<Uuid>> = pool
        .scalar_opt(q("SELECT owner_id FROM filaments WHERE id = $1").bind(id))
        .await?;
    let owner = owner.ok_or(AppError::NotFound("filament"))?;
    if owner == Some(me) {
        return Ok(Access::Owner);
    }
    get_filament(pool, me, id).await.map(|_| Access::View)
}

pub async fn require_owner(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    match access(pool, me, id).await? {
        Access::Owner => Ok(()),
        _ => Err(AppError::Forbidden(
            "Only the filament's owner can change it.".into(),
        )),
    }
}

/// Reuses an existing filament when the same product page or the same
/// brand/material/product/color/diameter already exists; otherwise inserts it.
pub async fn find_or_create(tx: &mut Tx, owner: Uuid, mut input: NewFilament) -> AppResult<Uuid> {
    input.normalize();
    if input.color_name.is_empty() {
        return Err(AppError::BadRequest("color_name is required".into()));
    }
    let brand_id = upsert_brand(tx, &input.brand_name).await?;
    let material_id = material_id_by_code(tx, &input.material_code).await?;

    let existing: Option<Uuid> = tx
        .scalar_opt(
            q(r#"
        SELECT id FROM filaments
        WHERE owner_id = $7
          AND (($1 IS NOT NULL AND source_url = $1)
            OR (brand_id = $2 AND material_id = $3
                AND lower(coalesce(product_name, '')) = lower(coalesce($4, ''))
                AND lower(color_name) = lower($5)
                AND diameter_mm = $6))
        LIMIT 1
        "#)
            .bind(&input.source_url)
            .bind(brand_id)
            .bind(material_id)
            .bind(&input.product_name)
            .bind(&input.color_name)
            .bind(input.diameter_mm)
            .bind(owner),
        )
        .await?;
    if let Some(existing) = existing {
        return Ok(existing);
    }

    let s = &input.specs;
    let scraped_at = (input.spec_source != SpecSource::Manual).then(now);
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO filaments (
            brand_id, material_id, product_name, color_name, color_hex, color_hex_secondary,
            diameter_mm, nominal_weight_g, typical_tare_g,
            nozzle_temp_min_c, nozzle_temp_max_c, bed_temp_min_c, bed_temp_max_c,
            print_speed_min_mm_s, print_speed_max_mm_s, drying_temp_c, drying_time_min, density_g_cm3, td_value,
            source_url, image_url, spec_source, scraped_at, scrape_raw, owner_id,
            id, created_at, updated_at
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
            $19, $20, $21, $22, $23, $24, $25, $26, $27, $27
        )
        "#)
        .bind(brand_id)
        .bind(material_id)
        .bind(&input.product_name)
        .bind(&input.color_name)
        .bind(&input.color_hex)
        .bind(&input.color_hex_secondary)
        .bind(input.diameter_mm)
        .bind(input.nominal_weight_g)
        .bind(input.typical_tare_g)
        .bind(s.nozzle_temp_min_c)
        .bind(s.nozzle_temp_max_c)
        .bind(s.bed_temp_min_c)
        .bind(s.bed_temp_max_c)
        .bind(s.print_speed_min_mm_s)
        .bind(s.print_speed_max_mm_s)
        .bind(s.drying_temp_c)
        .bind(s.drying_time_min)
        .bind(s.density_g_cm3)
        .bind(s.td_value)
        .bind(&input.source_url)
        .bind(&input.image_url)
        .bind(input.spec_source)
        .bind(scraped_at)
        .bind(input.scrape_raw.clone())
        .bind(owner)
        .bind(id)
        .bind(now()),
    )
    .await?;
    Ok(id)
}

/// Replaces a filament's details. Every spool of this filament sees the
/// change. The brand is created if it's new; the material must exist.
pub async fn update_filament(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    mut input: NewFilament,
) -> AppResult<Filament> {
    input.normalize();
    if input.color_name.is_empty() {
        return Err(AppError::BadRequest("color_name is required".into()));
    }
    require_owner(pool, me, id).await?;
    let mut tx = pool.begin().await?;
    let brand_id = upsert_brand(&mut tx, &input.brand_name).await?;
    let material_id = material_id_by_code(&mut tx, &input.material_code).await?;
    let s = &input.specs;
    let n = tx
        .run(
            q(r#"
        UPDATE filaments SET
            brand_id = $2, material_id = $3, product_name = $4, color_name = $5,
            color_hex = $6, color_hex_secondary = $7, diameter_mm = $8,
            nominal_weight_g = $9, typical_tare_g = $10,
            nozzle_temp_min_c = $11, nozzle_temp_max_c = $12,
            bed_temp_min_c = $13, bed_temp_max_c = $14,
            print_speed_min_mm_s = $15, print_speed_max_mm_s = $16,
            drying_temp_c = $17, drying_time_min = $18,
            density_g_cm3 = $19, td_value = $20,
            source_url = $21, image_url = $22, updated_at = $23
        WHERE id = $1
        "#)
            .bind(id)
            .bind(brand_id)
            .bind(material_id)
            .bind(&input.product_name)
            .bind(&input.color_name)
            .bind(&input.color_hex)
            .bind(&input.color_hex_secondary)
            .bind(input.diameter_mm)
            .bind(input.nominal_weight_g)
            .bind(input.typical_tare_g)
            .bind(s.nozzle_temp_min_c)
            .bind(s.nozzle_temp_max_c)
            .bind(s.bed_temp_min_c)
            .bind(s.bed_temp_max_c)
            .bind(s.print_speed_min_mm_s)
            .bind(s.print_speed_max_mm_s)
            .bind(s.drying_temp_c)
            .bind(s.drying_time_min)
            .bind(s.density_g_cm3)
            .bind(s.td_value)
            .bind(&input.source_url)
            .bind(&input.image_url)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("filament"));
    }
    tx.commit().await?;
    get_filament(pool, me, id).await
}
