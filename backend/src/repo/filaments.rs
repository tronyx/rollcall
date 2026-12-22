use super::{
    lookups::{material_id_by_code, upsert_brand},
    spool_visible,
};
use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{Access, ExtraColors, Filament, Finish, MultiColor, NewFilament, SpecSource},
};
use uuid::Uuid;

/// Lists your filaments, or fetches one when `id` is given: yours, or one
/// with a spool you can see.
async fn query_filaments(pool: &Db, me: Uuid, id: Option<Uuid>) -> AppResult<Vec<Filament>> {
    let sql = format!(
        r#"
        SELECT f.id, f.brand_id, b.name AS brand_name, f.material_id, m.code AS material_code,
               f.product_name, f.color_name, f.color_hex, f.color_hex_secondary,
               f.extra_color_hexes, f.multi_color, f.finish, f.diameter_mm,
               f.nominal_weight_g, f.typical_tare_g,
               f.nozzle_temp_min_c, f.nozzle_temp_max_c, f.bed_temp_min_c, f.bed_temp_max_c,
               f.print_speed_min_mm_s, f.print_speed_max_mm_s, f.drying_temp_c, f.drying_time_min,
               f.density_g_cm3, f.td_value, f.source_url, f.image_url, f.is_abrasive,
               f.reorder_below, f.spec_source, f.scraped_at, f.created_at, f.updated_at
        FROM filaments f
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE ($1 IS NULL AND f.owner_id = $2)
           OR (f.id = $1 AND (f.owner_id = $2 OR EXISTS (
                SELECT 1 FROM spools s WHERE s.filament_id = f.id
                  AND {})))
        ORDER BY lower(b.name), m.code, lower(f.color_name)
        "#,
        spool_visible("s.owner_id", "s.location_id", "$2")
    );
    let rows: Vec<Filament> = pool.all(q(sql).bind(id).bind(me)).await?;
    Ok(rows.into_iter().map(Filament::computed).collect())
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
/// brand/material/product/color/diameter/finish already exists; otherwise
/// inserts it. No finish is Standard, a finish of its own.
pub async fn find_or_create(tx: &mut Tx, owner: Uuid, mut input: NewFilament) -> AppResult<Uuid> {
    input.normalize();
    if input.color_name.is_empty() {
        return Err(AppError::BadRequest("color_name is required".into()));
    }
    input.check()?;
    let brand_id = upsert_brand(tx, &input.brand_name).await?;
    let material_id = material_id_by_code(tx, &input.material_code).await?;
    // Left out, it's worked out from the names, for matching too.
    let finish = input.finish_or(None);

    // The same product first: a product page is often shared by several
    // colours and finishes, so it joins one only when nothing matches.
    let same = "brand_id = $2 AND material_id = $3
                AND lower(coalesce(product_name, '')) = lower(coalesce($4, ''))
                AND lower(color_name) = lower($5)
                AND diameter_mm = $6
                AND coalesce(finish, '') = coalesce($8, '')";
    let existing: Option<Uuid> = tx
        .scalar_opt(
            q(format!(
                "SELECT id FROM filaments
                 WHERE owner_id = $7 AND (($1 IS NOT NULL AND source_url = $1) OR ({same}))
                 ORDER BY CASE WHEN {same} THEN 0 ELSE 1 END
                 LIMIT 1"
            ))
            .bind(&input.source_url)
            .bind(brand_id)
            .bind(material_id)
            .bind(&input.product_name)
            .bind(&input.color_name)
            .bind(input.diameter_mm)
            .bind(owner)
            .bind(finish),
        )
        .await?;
    if let Some(existing) = existing {
        // A product page given now is kept when the filament has none yet,
        // and no other filament of the owner has it.
        let taken = match &input.source_url {
            Some(url) => tx
                .scalar_opt::<Uuid>(
                    q("SELECT id FROM filaments WHERE owner_id = $1 AND source_url = $2")
                        .bind(owner)
                        .bind(url),
                )
                .await?
                .is_some(),
            None => true,
        };
        if let Some(url) = input.source_url.as_ref().filter(|_| !taken) {
            tx.run(
                q("UPDATE filaments SET source_url = $1 WHERE id = $2 AND source_url IS NULL")
                    .bind(url)
                    .bind(existing),
            )
            .await?;
        }
        return Ok(existing);
    }

    // What the product page or person left out, the material fills in.
    apply_material_defaults(tx, material_id, &mut input.specs).await?;
    let extra = input.extra_colors(None);
    let multi_color = input.multi_color_or(&extra, None);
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
            id, created_at, updated_at, is_abrasive, extra_color_hexes, multi_color, finish
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
            $19, $20, $21, $22, $23, $24, $25, $26, $27, $27, $28, $29, $30, $31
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
        .bind(now())
        .bind(input.is_abrasive)
        .bind(extra.stored())
        .bind(multi_color)
        .bind(finish),
    )
    .await?;
    Ok(id)
}

/// Fills a new filament's empty temperatures, drying settings and density
/// from its material's defaults.
async fn apply_material_defaults(
    tx: &mut Tx,
    material_id: Uuid,
    s: &mut crate::models::FilamentSpecs,
) -> AppResult<()> {
    let m: Option<crate::models::Material> = tx
        .opt(q(format!("{} WHERE id = $1", super::lookups::MATERIAL_SELECT)).bind(material_id))
        .await?;
    let Some(m) = m else { return Ok(()) };
    // A range comes over whole, so a page's minimum never meets a default maximum.
    if s.nozzle_temp_min_c.is_none() && s.nozzle_temp_max_c.is_none() {
        s.nozzle_temp_min_c = m.default_nozzle_temp_min_c;
        s.nozzle_temp_max_c = m.default_nozzle_temp_max_c;
    }
    if s.bed_temp_min_c.is_none() && s.bed_temp_max_c.is_none() {
        s.bed_temp_min_c = m.default_bed_temp_min_c;
        s.bed_temp_max_c = m.default_bed_temp_max_c;
    }
    if s.drying_temp_c.is_none() && s.drying_time_min.is_none() {
        s.drying_temp_c = m.default_drying_temp_c;
        s.drying_time_min = m.default_drying_time_min;
    }
    s.density_g_cm3 = s.density_g_cm3.or(m.density_g_cm3);
    Ok(())
}

/// What a filament keeps when a change leaves it out.
#[derive(sqlx::FromRow)]
struct Kept {
    #[sqlx(try_from = "Option<String>")]
    extra_color_hexes: ExtraColors,
    multi_color: Option<MultiColor>,
    finish: Option<Finish>,
}

/// Replaces a filament's details. Every spool of this filament sees the
/// change. The brand and the material are created if they're new. Colors
/// after the second, the finish and how the colors are carried stay as they
/// are when the request leaves them out, so a client from before they
/// existed doesn't wipe them.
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
    input.check()?;
    require_owner(pool, me, id).await?;
    let mut tx = pool.begin().await?;
    let owner: Option<Uuid> = tx
        .scalar(q("SELECT owner_id FROM filaments WHERE id = $1").bind(id))
        .await?;
    if let Some(owner) = owner
        && same_identity(&mut tx, owner, &input, id).await?.is_some()
    {
        return Err(AppError::Conflict(
            "You already have a filament with this brand, material, product, color, diameter \
             and finish. To move this spool to it, choose Only this spool."
                .into(),
        ));
    }
    write(&mut tx, id, &input).await?;
    tx.commit().await?;
    get_filament(pool, me, id).await
}

/// Writes `input` over the filament `id`, as [`update_filament`] does once
/// the input is checked. A missing filament is a 404.
async fn write(tx: &mut Tx, id: Uuid, input: &NewFilament) -> AppResult<()> {
    let brand_id = upsert_brand(tx, &input.brand_name).await?;
    let material_id = material_id_by_code(tx, &input.material_code).await?;
    let kept: Kept = tx
        .opt(
            q("SELECT extra_color_hexes, multi_color, finish FROM filaments WHERE id = $1")
                .bind(id),
        )
        .await?
        .ok_or(AppError::NotFound("filament"))?;
    let extra = input.extra_colors(Some(&kept.extra_color_hexes));
    let multi_color = input.multi_color_or(&extra, Some(kept.multi_color));
    let finish = input.finish_or(Some(kept.finish));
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
            source_url = $21, image_url = $22, updated_at = $23, is_abrasive = $24,
            extra_color_hexes = $25, multi_color = $26, finish = $27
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
            .bind(now())
            .bind(input.is_abrasive)
            .bind(extra.stored())
            .bind(multi_color)
            .bind(finish),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("filament"));
    }
    Ok(())
}

/// Another of `owner`'s filaments that `input` would be the same as, by
/// the identity index (brand, material, product, color, diameter and
/// finish), leaving out `not`. The finish left out of `input` is kept from
/// `not`, as a change keeps it.
async fn same_identity(
    tx: &mut Tx,
    owner: Uuid,
    input: &NewFilament,
    not: Uuid,
) -> AppResult<Option<Uuid>> {
    let brand_id = upsert_brand(tx, &input.brand_name).await?;
    let material_id = material_id_by_code(tx, &input.material_code).await?;
    let kept: Option<Finish> = tx
        .scalar(q("SELECT finish FROM filaments WHERE id = $1").bind(not))
        .await?;
    let finish = input.finish_or(Some(kept));
    Ok(tx
        .scalar_opt(
            q(r#"
        SELECT id FROM filaments
        WHERE owner_id = $1 AND id <> $8 AND brand_id = $2 AND material_id = $3
          AND lower(coalesce(product_name, '')) = lower(coalesce($4, ''))
          AND lower(color_name) = lower($5)
          AND diameter_mm = $6
          AND coalesce(finish, '') = coalesce($7, '')
        "#)
            .bind(owner)
            .bind(brand_id)
            .bind(material_id)
            .bind(&input.product_name)
            .bind(&input.color_name)
            .bind(input.diameter_mm)
            .bind(finish)
            .bind(not),
        )
        .await?)
}

/// The columns of a `tuned_settings` row that a copy for another filament
/// keeps: all but its id and filament.
pub(crate) const TUNED_COPIED: &[&str] = &[
    "printer_id",
    "nozzle_temp_c",
    "first_layer_nozzle_temp_c",
    "bed_temp_c",
    "print_speed_mm_s",
    "max_volumetric_speed_mm3_s",
    "flow_ratio",
    "pressure_advance",
    "retraction_length_mm",
    "retraction_speed_mm_s",
    "fan_speed_pct",
    "drying_temp_c",
    "drying_time_min",
    "notes",
    "verified_at",
    "created_at",
    "updated_at",
    "nozzle_diameter_mm",
];

/// Gives filament `to` a copy of each of `from`'s tuned settings.
async fn copy_tuned(tx: &mut Tx, from: Uuid, to: Uuid) -> AppResult<()> {
    let rows: Vec<Uuid> = tx
        .column(q("SELECT id FROM tuned_settings WHERE filament_id = $1").bind(from))
        .await?;
    let columns = TUNED_COPIED.join(", ");
    for row in rows {
        tx.run(
            q(format!(
                "INSERT INTO tuned_settings (id, filament_id, {columns}) \
                 SELECT $1, $2, {columns} FROM tuned_settings WHERE id = $3"
            ))
            .bind(new_id())
            .bind(to)
            .bind(row),
        )
        .await?;
    }
    Ok(())
}

/// Changes the filament of one spool only, leaving it as it is for the
/// other spools of it. The change has to make it another filament (a
/// different brand, material, product, color, diameter or finish). When you
/// already have that one, the spool joins it, as it is; otherwise it gets a
/// new one with `input`, keeping what the edit doesn't say from the
/// filament it had, but not its product page, which stays with that one.
/// The new one also gets the old one's reorder level and tuned settings;
/// photos, barcodes and the slicer presets remembered for it stay with
/// the old one (a preset names one filament, and is remembered again when
/// a slice is matched to this spool). Only the owner of the spool and the
/// filament can. Returns the filament.
pub async fn change_for_spool(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    mut input: NewFilament,
) -> AppResult<Uuid> {
    input.normalize();
    if input.color_name.is_empty() {
        return Err(AppError::BadRequest("color_name is required".into()));
    }
    input.check()?;
    let (access, owner) = super::spools::access(pool, me, spool_id).await?;
    if access != Access::Owner {
        return Err(AppError::Forbidden(
            "Only the spool's owner can change its filament.".into(),
        ));
    }
    let old: Uuid = pool
        .scalar(q("SELECT filament_id FROM spools WHERE id = $1").bind(spool_id))
        .await?;
    require_owner(pool, me, old).await?;
    let mut tx = pool.begin().await?;
    let brand_id = upsert_brand(&mut tx, &input.brand_name).await?;
    let material_id = material_id_by_code(&mut tx, &input.material_code).await?;
    let kept: Kept = tx
        .one(
            q("SELECT extra_color_hexes, multi_color, finish FROM filaments WHERE id = $1")
                .bind(old),
        )
        .await?;
    let finish = input.finish_or(Some(kept.finish));
    // The filament it would be, as the identity index has it.
    let like: Option<Uuid> = tx
        .scalar_opt(
            q(r#"
        SELECT id FROM filaments
        WHERE owner_id = $1 AND brand_id = $2 AND material_id = $3
          AND lower(coalesce(product_name, '')) = lower(coalesce($4, ''))
          AND lower(color_name) = lower($5)
          AND diameter_mm = $6
          AND coalesce(finish, '') = coalesce($7, '')
        "#)
            .bind(owner)
            .bind(brand_id)
            .bind(material_id)
            .bind(&input.product_name)
            .bind(&input.color_name)
            .bind(input.diameter_mm)
            .bind(finish),
        )
        .await?;
    let to = match like {
        Some(same) if same == old => {
            return Err(AppError::BadRequest(
                "That's still the same filament. To change it for this spool only, change its \
                 brand, material, product, color, diameter or finish; other details are the \
                 same for every spool of a filament."
                    .into(),
            ));
        }
        Some(like) => like,
        None => {
            // A product page stays with the filament it's for.
            if let Some(url) = &input.source_url {
                let taken: bool = tx
                    .scalar(
                        q("SELECT EXISTS (SELECT 1 FROM filaments \
                           WHERE owner_id = $1 AND source_url = $2)")
                        .bind(owner)
                        .bind(url),
                    )
                    .await?;
                if taken {
                    input.source_url = None;
                }
            }
            let id = new_id();
            let at = now();
            tx.run(
                q(r#"
            INSERT INTO filaments (
                id, owner_id, brand_id, material_id, product_name, color_name, diameter_mm,
                finish, spec_source, scraped_at, scrape_raw, extra_color_hexes, multi_color,
                reorder_below, created_at, updated_at
            )
            SELECT $1, $2, $3, $4, $5, $6, $7, $8, spec_source, scraped_at, scrape_raw,
                extra_color_hexes, multi_color, reorder_below, $9, $9
            FROM filaments WHERE id = $10
            "#)
                .bind(id)
                .bind(owner)
                .bind(brand_id)
                .bind(material_id)
                .bind(&input.product_name)
                .bind(&input.color_name)
                .bind(input.diameter_mm)
                .bind(finish)
                .bind(at)
                .bind(old),
            )
            .await?;
            write(&mut tx, id, &input).await?;
            copy_tuned(&mut tx, old, id).await?;
            id
        }
    };
    tx.run(
        q("UPDATE spools SET filament_id = $2, updated_at = $3 WHERE id = $1")
            .bind(spool_id)
            .bind(to)
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    Ok(to)
}
