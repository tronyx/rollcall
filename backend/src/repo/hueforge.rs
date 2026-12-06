//! Your filaments as a CSV in HueForge's filament library layout, so
//! HueForge can load them without retyping.

use super::{filaments, spool_csv::guard};
use crate::{db::Db, db::q, error::AppResult};
use std::collections::HashSet;
use uuid::Uuid;

/// HueForge's columns, in order.
pub const COLUMNS: &[&str] = &[
    "Brand",
    "Type",
    "Color",
    "Name",
    "TD",
    "Tags",
    "Secondary_Type",
    "Secondary_Color",
    "Secondary_Strength",
    "Owned",
    "Uuid",
];

/// The file, and how many filaments were left out for having no color, no
/// TD or more than one color. HueForge blends layers of one color with one
/// TD, so a co-extruded or gradient filament has no place in its library,
/// and writing only its first color would give blends that never print.
pub async fn export(pool: &Db, me: Uuid) -> AppResult<(Vec<u8>, usize)> {
    let owned: HashSet<Uuid> = pool
        .column::<Uuid>(
            q("SELECT DISTINCT filament_id FROM spools
               WHERE owner_id = $1 AND status NOT IN ('empty', 'archived')")
            .bind(me),
        )
        .await?
        .into_iter()
        .collect();
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(COLUMNS).map_err(anyhow::Error::from)?;
    let mut skipped = 0;
    for f in filaments::list_filaments(pool, me).await? {
        let (Some(hex), Some(td)) = (f.color_hex.as_deref(), f.specs.td_value) else {
            skipped += 1;
            continue;
        };
        // A second color is there whenever there are several.
        if f.color_hex_secondary.is_some() {
            skipped += 1;
            continue;
        }
        // Names can come from a product page: see `spool_csv::guard`.
        w.write_record([
            guard(&f.brand_name).as_str(),
            guard(&f.material_code).as_str(),
            &hex.to_uppercase(),
            guard(&f.color_name).as_str(),
            &td.normalize().to_string(),
            "",
            "",
            "",
            "",
            if owned.contains(&f.id) {
                "TRUE"
            } else {
                "FALSE"
            },
            &f.id.to_string(),
        ])
        .map_err(anyhow::Error::from)?;
    }
    let bytes = w.into_inner().map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok((bytes, skipped))
}
