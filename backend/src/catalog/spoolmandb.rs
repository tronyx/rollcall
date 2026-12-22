//! SpoolmanDB's compiled `filaments.json`, read into entries.

use super::{
    Entry, Size, Source, Status,
    cache::read_json,
    names::{material_code, spoolmandb_keys},
    ofd::colors_of,
    sort_sizes,
};
use crate::models::{Finish, MultiColor};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::HashMap;

// SpoolmanDB's compiled filaments.json: one row per color, weight and
// diameter. Only the fields Rollcall reads.

#[derive(Deserialize)]
pub(super) struct SpoolmanRow {
    id: String,
    manufacturer: String,
    /// The color's name, sometimes with a finish ("Matte Ivory White").
    name: String,
    material: String,
    density: Option<f64>,
    weight: Option<f64>,
    spool_weight: Option<f64>,
    diameter: Option<f64>,
    color_hex: Option<String>,
    color_hexes: Option<Vec<String>>,
    /// "matte" or "glossy".
    finish: Option<String>,
    /// "coaxial" (side by side in the strand) or "longitudinal" (along it).
    multi_color_direction: Option<String>,
    /// "marble" or "sparkle".
    pattern: Option<String>,
    translucent: Option<bool>,
    glow: Option<bool>,
    transmission_distance: Option<f64>,
    extruder_temp: Option<f64>,
    extruder_temp_range: Option<Vec<f64>>,
    bed_temp: Option<f64>,
    bed_temp_range: Option<Vec<f64>>,
}

/// Reads SpoolmanDB's `filaments.json` into one entry per color, with its
/// weights and diameters as sizes.
pub(super) fn parse_spoolmandb(bytes: &[u8]) -> Result<(Vec<Entry>, Status)> {
    let rows: Vec<SpoolmanRow> = read_json(bytes)?;
    let deg = |v: f64| (v > 0.0 && v < 1000.0).then(|| v.round() as i32);
    // A single value, or a range of two.
    let temps = |one: Option<f64>, range: &Option<Vec<f64>>| match range.as_deref() {
        Some([lo, hi]) => (deg(*lo), deg(*hi)),
        _ => {
            let t = one.and_then(deg);
            (t, t)
        }
    };
    let mut entries: Vec<Entry> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in &rows {
        let (brand, name) = (r.manufacturer.trim(), r.name.trim());
        if brand.is_empty() || name.is_empty() || r.material.trim().is_empty() {
            continue;
        }
        let material = material_code(&r.material);
        let size = match (r.weight, r.diameter) {
            (Some(w), Some(d)) if w > 0.0 && d > 0.0 => Some(Size {
                weight_g: w,
                diameter_mm: d,
                tare_g: r.spool_weight.filter(|w| *w > 0.0),
                discontinued: false,
                from_id: None,
                barcodes: Vec::new(),
                shared_barcodes: Vec::new(),
            }),
            _ => None,
        };
        // The row id ends with the weight, diameter and spool type.
        let color_id = r.id.rsplitn(4, '_').last().unwrap_or(&r.id);
        let keys = spoolmandb_keys(brand, &material, r.material.trim(), name);
        if let Some(&i) = index.get(&keys[0]) {
            if let Some(size) = size {
                entries[i].sizes.push(size);
            }
            continue;
        }
        let (nozzle_min, nozzle_max) = temps(r.extruder_temp, &r.extruder_temp_range);
        let (bed_min, bed_max) = temps(r.bed_temp, &r.bed_temp_range);
        // One color, or the list for a filament of several.
        let hexes: Vec<String> = match r.color_hexes.as_deref() {
            Some(list) if !list.is_empty() => list.iter().filter_map(|h| spoolman_hex(h)).collect(),
            _ => r
                .color_hex
                .as_deref()
                .and_then(spoolman_hex)
                .into_iter()
                .collect(),
        };
        let names = [Some(r.material.trim()), Some(name)];
        let direction = match r.multi_color_direction.as_deref() {
            Some("coaxial") => Some(MultiColor::Coextruded),
            Some("longitudinal") => Some(MultiColor::Gradient),
            _ => None,
        };
        let (color_hex, color_hexes, multi_color) = colors_of(hexes, direction, &names);
        index.insert(keys[0].clone(), entries.len());
        entries.push(Entry {
            id: format!("spoolmandb:{color_id}"),
            source: Source::SpoolmanDb,
            haystack: format!("{brand} {} {} {name}", r.material, material).to_lowercase(),
            keys,
            key_material: material.clone(),
            line: String::new(),
            brand_name: brand.to_string(),
            product_name: r.material.trim().to_string(),
            finish: spoolman_finish(r).or_else(|| Finish::guess(&material, &names)),
            material_code: material,
            color_name: name.to_string(),
            color_hex,
            color_hexes,
            multi_color,
            nozzle_temp_min_c: nozzle_min,
            nozzle_temp_max_c: nozzle_max,
            bed_temp_min_c: bed_min,
            bed_temp_max_c: bed_max,
            print_speed_min_mm_s: None,
            print_speed_max_mm_s: None,
            drying_temp_c: None,
            drying_time_min: None,
            density_g_cm3: r.density.filter(|d| *d > 0.0 && *d < 10.0),
            td_value: r.transmission_distance.filter(|t| *t > 0.0 && *t < 100.0),
            discontinued: false,
            sizes: size.into_iter().collect(),
        });
    }
    for e in &mut entries {
        sort_sizes(&mut e.sizes);
    }
    if entries.is_empty() {
        bail!("the catalog has no filaments");
    }
    let status = Status {
        source: Source::SpoolmanDb,
        name: Source::SpoolmanDb.label(),
        version: None,
        generated_at: None,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status))
}

/// What a SpoolmanDB row says about the finish, most telling first: it
/// glows, has a pattern, is translucent, or is matte or glossy.
pub(super) fn spoolman_finish(r: &SpoolmanRow) -> Option<Finish> {
    if r.glow == Some(true) {
        return Some(Finish::Glow);
    }
    match r.pattern.as_deref() {
        Some("sparkle") => return Some(Finish::Sparkle),
        Some("marble") => return Some(Finish::Marble),
        _ => {}
    }
    if r.translucent == Some(true) {
        return Some(Finish::Translucent);
    }
    match r.finish.as_deref() {
        Some("matte") => Some(Finish::Matte),
        Some("glossy") => Some(Finish::Glossy),
        _ => None,
    }
}

/// "013220" or "013220CC" (with alpha) as "#013220".
pub(super) fn spoolman_hex(h: &str) -> Option<String> {
    let h = h.trim().trim_start_matches('#');
    (matches!(h.len(), 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", h[..6].to_uppercase()))
}
