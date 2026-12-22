//! The Open Filament Database's `all.json`, read into entries.

use super::{
    Entry, Size, Source, Status,
    cache::read_json,
    names::{ofd_keys, product_line, product_name},
    sort_sizes,
};
use crate::{
    materials,
    models::{Finish, MAX_COLORS, MultiColor},
};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::HashMap;

// The parts of all.json Rollcall reads; everything else is ignored.

#[derive(Deserialize)]
struct All {
    version: Option<String>,
    generated_at: Option<String>,
    #[serde(default)]
    brands: Vec<Brand>,
    #[serde(default)]
    materials: Vec<Material>,
    #[serde(default)]
    filaments: Vec<Filament>,
    #[serde(default)]
    variants: Vec<Variant>,
    #[serde(default)]
    sizes: Vec<SizeRow>,
}

#[derive(Deserialize)]
struct Brand {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Material {
    id: String,
    material: String,
}

#[derive(Deserialize)]
struct Filament {
    id: String,
    brand_id: String,
    material_id: String,
    name: String,
    min_print_temperature: Option<f64>,
    max_print_temperature: Option<f64>,
    min_bed_temperature: Option<f64>,
    max_bed_temperature: Option<f64>,
    min_print_speed: Option<f64>,
    max_print_speed: Option<f64>,
    dry_temperature: Option<f64>,
    /// Hours.
    dry_time: Option<f64>,
    density: Option<f64>,
    #[serde(default)]
    discontinued: bool,
}

#[derive(Deserialize)]
struct Variant {
    id: String,
    filament_id: String,
    name: String,
    /// One color, or a list for a filament of several.
    color_hex: Option<serde_json::Value>,
    /// What the color is like, as flags: `"translucent": true` and so on.
    traits: Option<serde_json::Value>,
    #[serde(default)]
    discontinued: bool,
}

/// An Open Filament Database color's hex codes: the one it has, or each of
/// its list. Anything else there is no color.
fn ofd_hexes(v: Option<&serde_json::Value>) -> Vec<String> {
    match v {
        Some(serde_json::Value::String(one)) => ofd_hex(one).into_iter().collect(),
        Some(serde_json::Value::Array(many)) => many
            .iter()
            .filter_map(|h| h.as_str().and_then(ofd_hex))
            .collect(),
        _ => Vec::new(),
    }
}

/// The finish an Open Filament Database color's traits name, most telling
/// first, and whether its colors are side by side or change along it.
fn ofd_traits(traits: Option<&serde_json::Value>) -> (Option<Finish>, Option<MultiColor>) {
    let Some(traits) = traits.and_then(serde_json::Value::as_object) else {
        return (None, None);
    };
    let has = |name: &str| traits.get(name).and_then(serde_json::Value::as_bool) == Some(true);
    let finish = [
        (Finish::Glow, &["glow"][..]),
        (Finish::Sparkle, &["glitter", "sparkle"]),
        (Finish::Marble, &["imitates_marble"]),
        (Finish::Wood, &["imitates_wood", "contains_wood"]),
        (Finish::Silk, &["silk"]),
        (Finish::Matte, &["matte"]),
        (Finish::Translucent, &["translucent", "transparent"]),
        (Finish::Carbon, &["contains_carbon_fiber"]),
    ]
    .into_iter()
    .find(|(_, names)| names.iter().any(|n| has(n)))
    .map(|(f, _)| f);
    let multi = if has("gradual_color_change") {
        Some(MultiColor::Gradient)
    } else if has("coextruded") {
        Some(MultiColor::Coextruded)
    } else {
        None
    };
    (finish, multi)
}

/// "#3d3e3d" as "#3D3E3D"; anything else isn't a color.
pub(super) fn ofd_hex(h: &str) -> Option<String> {
    (h.len() == 7 && h.starts_with('#') && h[1..].chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| h.to_uppercase())
}

/// An entry's colors and how they're carried: the kind the source gave or
/// the names suggest, and none at all for fewer than two colors.
pub(super) fn colors_of(
    mut hexes: Vec<String>,
    multi: Option<MultiColor>,
    names: &[Option<&str>],
) -> (Option<String>, Vec<String>, Option<MultiColor>) {
    hexes.truncate(MAX_COLORS);
    let multi = (hexes.len() > 1)
        .then(|| multi.or_else(|| MultiColor::guess(names)))
        .flatten();
    (hexes.first().cloned(), hexes, multi)
}

#[derive(Deserialize)]
struct SizeRow {
    variant_id: String,
    filament_weight: Option<f64>,
    diameter: Option<f64>,
    empty_spool_weight: Option<f64>,
    #[serde(default)]
    discontinued: bool,
    // The box's barcode, under any of the names the database has used.
    gtin: Option<serde_json::Value>,
    ean: Option<serde_json::Value>,
    upc: Option<serde_json::Value>,
    barcode: Option<serde_json::Value>,
}

/// The barcodes in some fields of a record: a code as text or a number, or
/// a list of them, each as Rollcall keeps a scanned code. One that isn't a
/// code is left out, and each is listed once.
pub(super) fn codes_in(fields: &[Option<serde_json::Value>]) -> Vec<String> {
    fn add(v: &serde_json::Value, out: &mut Vec<String>) {
        let code = match v {
            serde_json::Value::String(t) => gtin(t, false),
            serde_json::Value::Number(n) => n.as_u64().and_then(|n| gtin(&n.to_string(), true)),
            serde_json::Value::Array(list) => {
                for v in list {
                    add(v, out);
                }
                return;
            }
            _ => return,
        };
        if let Some(code) = code
            && let Ok(code) = crate::repo::barcodes::normalize(&code)
            && !out.contains(&code)
        {
            out.push(code);
        }
    }
    let mut out = Vec::new();
    for v in fields.iter().flatten() {
        add(v, &mut out);
    }
    out
}

/// A box barcode as a scanner reads it, from how a catalog wrote it: the
/// digits of an EAN-8, UPC-A, EAN-13 or GTIN-14 with a right check digit,
/// without dashes or spaces, a GTIN-14 that's an EAN-13 with a 0 in front
/// as that EAN-13. Written as a number, a code lost its leading 0s: a
/// 7-digit one is an EAN-8's, 9 to 11 digits a UPC-A's. Anything else,
/// such as "TBD", isn't a code.
fn gtin(text: &str, from_number: bool) -> Option<String> {
    let mut d: String = text
        .trim()
        .chars()
        .filter(|c| *c != ' ' && *c != '-')
        .collect();
    if d.is_empty() || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if from_number {
        let to = match d.len() {
            7 => 8,
            9..=11 => 12,
            n => n,
        };
        d = format!("{d:0>to$}");
    }
    if ![8, 12, 13, 14].contains(&d.len()) {
        return None;
    }
    // The check digit: the others weighted 3, 1, 3… from the right.
    let digits: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    let (body, check) = digits.split_at(digits.len() - 1);
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| if i % 2 == 0 { v * 3 } else { *v })
        .sum();
    if (10 - sum % 10) % 10 != check[0] {
        return None;
    }
    if d.len() == 14 && d.starts_with('0') {
        d.remove(0);
    }
    Some(d)
}

/// Takes a code more than one record carries out of their sizes' own
/// codes, into `shared_barcodes`.
pub(super) fn share_codes<'a>(sizes: impl Iterator<Item = (&'a str, &'a mut Vec<Size>)>) {
    let mut sizes: Vec<(&str, &mut Vec<Size>)> = sizes.collect();
    let mut owners: HashMap<String, Vec<&str>> = HashMap::new();
    for (id, list) in &sizes {
        for code in list.iter().flat_map(|s| &s.barcodes) {
            let o = owners.entry(code.clone()).or_default();
            if !o.contains(id) {
                o.push(id);
            }
        }
    }
    for (_, list) in &mut sizes {
        for size in list.iter_mut() {
            let (shared, own) = std::mem::take(&mut size.barcodes)
                .into_iter()
                .partition(|c| owners.get(c).is_some_and(|o| o.len() > 1));
            size.barcodes = own;
            size.shared_barcodes = shared;
        }
    }
}

/// Reads the Open Filament Database's `all.json` into one entry per color.
pub(super) fn parse(bytes: &[u8]) -> Result<(Vec<Entry>, Status)> {
    let json: All = read_json(bytes)?;

    let brands: HashMap<&str, &str> = json
        .brands
        .iter()
        .map(|b| (b.id.as_str(), b.name.as_str()))
        .collect();
    let materials: HashMap<&str, &str> = json
        .materials
        .iter()
        .map(|m| (m.id.as_str(), m.material.as_str()))
        .collect();
    let filaments: HashMap<&str, &Filament> =
        json.filaments.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut sizes: HashMap<&str, Vec<Size>> = HashMap::new();
    for s in &json.sizes {
        let (Some(weight_g), Some(diameter_mm)) = (s.filament_weight, s.diameter) else {
            continue;
        };
        sizes.entry(s.variant_id.as_str()).or_default().push(Size {
            weight_g,
            diameter_mm,
            tare_g: s.empty_spool_weight.filter(|w| *w > 0.0),
            discontinued: s.discontinued,
            from_id: None,
            barcodes: codes_in(&[
                s.gtin.clone(),
                s.ean.clone(),
                s.upc.clone(),
                s.barcode.clone(),
            ]),
            shared_barcodes: Vec::new(),
        });
    }
    share_codes(sizes.iter_mut().map(|(id, list)| (*id, list)));

    let deg = |v: Option<f64>| {
        v.filter(|v| *v > 0.0 && *v < 1000.0)
            .map(|v| v.round() as i32)
    };
    let mut entries = Vec::with_capacity(json.variants.len());
    for v in &json.variants {
        let Some(f) = filaments.get(v.filament_id.as_str()) else {
            continue;
        };
        let (Some(brand), Some(material)) = (
            brands.get(f.brand_id.as_str()),
            materials.get(f.material_id.as_str()),
        ) else {
            continue;
        };
        let product = product_name(brand, &f.name);
        let mut sizes = sizes.remove(v.id.as_str()).unwrap_or_default();
        sort_sizes(&mut sizes);
        let haystack = format!("{brand} {material} {product} {}", v.name).to_lowercase();
        let material_code =
            materials::from_text(material).unwrap_or_else(|| material.to_uppercase());
        let names = [Some(product.as_str()), Some(v.name.as_str())];
        let (trait_finish, trait_multi) = ofd_traits(v.traits.as_ref());
        let hexes = ofd_hexes(v.color_hex.as_ref());
        let (color_hex, color_hexes, multi_color) = colors_of(hexes, trait_multi, &names);
        entries.push(Entry {
            id: v.id.clone(),
            source: Source::Ofd,
            keys: ofd_keys(brand, material, &product, &v.name),
            key_material: material.to_string(),
            line: product_line(&product, brand, &material_code),
            brand_name: brand.to_string(),
            finish: trait_finish.or_else(|| Finish::guess(&material_code, &names)),
            material_code,
            product_name: product,
            color_name: v.name.clone(),
            color_hex,
            color_hexes,
            multi_color,
            nozzle_temp_min_c: deg(f.min_print_temperature),
            nozzle_temp_max_c: deg(f.max_print_temperature),
            // A bed at 0 °C means no heated bed is needed; keep it.
            bed_temp_min_c: f
                .min_bed_temperature
                .filter(|v| (0.0..200.0).contains(v))
                .map(|v| v.round() as i32),
            bed_temp_max_c: f
                .max_bed_temperature
                .filter(|v| (0.0..200.0).contains(v))
                .map(|v| v.round() as i32),
            print_speed_min_mm_s: deg(f.min_print_speed),
            print_speed_max_mm_s: deg(f.max_print_speed),
            drying_temp_c: deg(f.dry_temperature),
            drying_time_min: f
                .dry_time
                .filter(|h| *h > 0.0 && *h < 100.0)
                .map(|h| (h * 60.0).round() as i32),
            density_g_cm3: f.density.filter(|d| *d > 0.0 && *d < 10.0),
            td_value: None,
            discontinued: v.discontinued || f.discontinued,
            sizes,
            haystack,
        });
    }
    if entries.is_empty() {
        bail!("the catalog has no filaments");
    }
    let status = Status {
        source: Source::Ofd,
        name: Source::Ofd.label(),
        version: json.version,
        generated_at: json.generated_at,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status))
}
