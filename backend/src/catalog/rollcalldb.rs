//! The Rollcall Filament Database's `filaments.json`: its additions, read
//! into entries, and its corrections.

use super::{
    Entry, Parsed, Size, Source, Status,
    cache::read_json,
    corrections::{Change, CorrectionRow, Corrections, SizeChange, changes, range, whole},
    ofd::{codes_in, colors_of, ofd_hex, share_codes},
    sort_sizes,
};
use crate::{
    materials,
    models::{Finish, MultiColor},
};
use anyhow::Result;
use serde::Deserialize;

// The Rollcall Filament Database's filaments.json: additions in Rollcall's
// catalog fields, and corrections to the other sources' records.

#[derive(Deserialize)]
struct RollcallDb {
    version: Option<String>,
    generated_at: Option<String>,
    #[serde(default)]
    additions: Vec<serde_json::Value>,
    #[serde(default)]
    corrections: Vec<serde_json::Value>,
}

/// A range as `[min, max]`.
pub(super) type Range = [Option<f64>; 2];

#[derive(Deserialize)]
struct Addition {
    id: String,
    brand: String,
    material: String,
    #[serde(default)]
    product: String,
    color: String,
    color_hex: Option<String>,
    #[serde(default)]
    color_hexes: Vec<String>,
    multi_color: Option<MultiColor>,
    finish: Option<Finish>,
    translucent: Option<bool>,
    glow: Option<bool>,
    density_g_cm3: Option<f64>,
    td_value: Option<f64>,
    nozzle_temp_c: Option<Range>,
    bed_temp_c: Option<Range>,
    print_speed_mm_s: Option<Range>,
    drying: Option<Drying>,
    #[serde(default)]
    discontinued: bool,
    #[serde(default)]
    sizes: Vec<AdditionSize>,
}

#[derive(Deserialize)]
pub(super) struct Drying {
    pub(super) temp_c: Option<f64>,
    pub(super) time_min: Option<f64>,
}

#[derive(Deserialize)]
struct AdditionSize {
    weight_g: f64,
    diameter_mm: f64,
    empty_spool_g: Option<f64>,
    #[serde(default)]
    discontinued: bool,
    #[serde(default)]
    barcodes: Vec<serde_json::Value>,
}

/// An addition as a catalog entry, or None when it has no name.
fn addition_entry(a: Addition) -> Option<Entry> {
    let (brand, material, color) = (a.brand.trim(), a.material.trim(), a.color.trim());
    if brand.is_empty() || material.is_empty() || color.is_empty() {
        return None;
    }
    let product = a.product.trim();
    let material_code = materials::from_text(material).unwrap_or_else(|| material.to_uppercase());
    let names = [Some(product), Some(color)];
    let hexes: Vec<String> = if a.color_hexes.is_empty() {
        a.color_hex
            .as_deref()
            .and_then(ofd_hex)
            .into_iter()
            .collect()
    } else {
        a.color_hexes.iter().filter_map(|h| ofd_hex(h)).collect()
    };
    let (color_hex, color_hexes, multi_color) = colors_of(hexes, a.multi_color, &names);
    let finish = a
        .finish
        .or((a.glow == Some(true)).then_some(Finish::Glow))
        .or((a.translucent == Some(true)).then_some(Finish::Translucent))
        .or_else(|| Finish::guess(&material_code, &names));
    let (nozzle_temp_min_c, nozzle_temp_max_c) = range(a.nozzle_temp_c);
    let (bed_temp_min_c, bed_temp_max_c) = range(a.bed_temp_c);
    let (print_speed_min_mm_s, print_speed_max_mm_s) = range(a.print_speed_mm_s);
    let mut sizes: Vec<Size> = a
        .sizes
        .iter()
        .filter(|s| s.weight_g > 0.0 && s.diameter_mm > 0.0)
        .map(|s| Size {
            weight_g: s.weight_g,
            diameter_mm: s.diameter_mm,
            tare_g: s.empty_spool_g.filter(|w| *w >= 0.0),
            discontinued: s.discontinued,
            from_id: None,
            barcodes: codes_in(&[Some(serde_json::Value::Array(s.barcodes.clone()))]),
            shared_barcodes: Vec::new(),
        })
        .collect();
    sort_sizes(&mut sizes);
    let mut e = Entry {
        id: a.id,
        source: Source::Rollcall,
        brand_name: brand.to_string(),
        material_code,
        product_name: product.to_string(),
        color_name: color.to_string(),
        color_hex,
        color_hexes,
        multi_color,
        finish,
        nozzle_temp_min_c,
        nozzle_temp_max_c,
        bed_temp_min_c,
        bed_temp_max_c,
        print_speed_min_mm_s,
        print_speed_max_mm_s,
        drying_temp_c: a.drying.as_ref().and_then(|d| d.temp_c).and_then(whole),
        drying_time_min: a.drying.as_ref().and_then(|d| d.time_min).and_then(whole),
        density_g_cm3: a.density_g_cm3.filter(|d| *d > 0.0 && *d < 10.0),
        td_value: a.td_value.filter(|t| *t > 0.0 && *t < 100.0),
        discontinued: a.discontinued,
        sizes,
        haystack: String::new(),
        keys: Vec::new(),
        key_material: material.to_string(),
        line: String::new(),
    };
    e.index();
    Some(e)
}

/// Reads the Rollcall Filament Database's `filaments.json`: its additions
/// as entries, and its corrections. An addition or a field Rollcall can't
/// read is left out, not the whole file.
pub(super) fn parse_rollcalldb(bytes: &[u8]) -> Result<Parsed> {
    let json: RollcallDb = read_json(bytes)?;
    let mut entries = Vec::with_capacity(json.additions.len());
    for a in json.additions {
        match serde_json::from_value::<Addition>(a) {
            Ok(a) => entries.extend(addition_entry(a)),
            Err(e) => tracing::warn!("Rollcall Filament Database: skipping an addition: {e}"),
        }
    }
    // A code on two additions doesn't say which filament it is.
    share_codes(entries.iter_mut().map(|e| (e.id.as_str(), &mut e.sizes)));
    let mut corrections = Corrections::default();
    let mut unused: Vec<String> = Vec::new();
    for c in json.corrections {
        let c: CorrectionRow = match serde_json::from_value(c) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("Rollcall Filament Database: skipping a correction: {e}");
                continue;
            }
        };
        for (key, value) in &c.fields {
            match changes(key, value) {
                Some(list) => {
                    for change in list {
                        let to = if change.is_identity() {
                            &mut corrections.identity
                        } else {
                            &mut corrections.specs
                        };
                        to.entry(c.upstream_id.clone()).or_default().push(change);
                    }
                }
                None => unused.push(key.clone()),
            }
        }
    }
    // A size's new weight last, so its other changes still find it.
    for f in corrections.specs.values_mut() {
        f.sort_by_key(|c| {
            matches!(
                c,
                Change::Size {
                    change: SizeChange::Weight(_),
                    ..
                }
            )
        });
    }
    if !unused.is_empty() {
        tracing::debug!(
            "Rollcall Filament Database: {} correction fields the catalog doesn't hold: {}",
            unused.len(),
            unused.join(", ")
        );
    }
    let status = Status {
        source: Source::Rollcall,
        name: Source::Rollcall.label(),
        version: json.version,
        generated_at: json.generated_at,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status, corrections))
}
