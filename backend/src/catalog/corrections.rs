//! The Rollcall Filament Database's corrections: what they change in a
//! record, and applying that to an entry.

use super::{
    Entry, Source,
    ofd::{colors_of, ofd_hex},
    rollcalldb::{Drying, Range},
    sort_sizes,
};
use crate::{
    materials,
    models::{Finish, MultiColor},
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
pub(super) struct CorrectionRow {
    pub(super) upstream_id: String,
    pub(super) fields: serde_json::Map<String, serde_json::Value>,
}

/// One change a correction makes, in Rollcall's catalog fields.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Brand(String),
    Material(String),
    Product(String),
    Color(String),
    ColorHex(String),
    ColorHexes(Vec<String>),
    MultiColor(MultiColor),
    Finish(Finish),
    NozzleTemp(Option<i32>, Option<i32>),
    BedTemp(Option<i32>, Option<i32>),
    PrintSpeed(Option<i32>, Option<i32>),
    DryingTemp(i32),
    DryingTime(i32),
    Density(f64),
    Td(f64),
    Discontinued(bool),
    /// To the size of this weight and diameter, if the record has it.
    Size {
        weight_g: f64,
        diameter_mm: f64,
        change: SizeChange,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum SizeChange {
    Weight(f64),
    Tare(f64),
    Discontinued(bool),
}

impl Change {
    /// A new brand, material, product line or color name: changes how
    /// records line up across the sources.
    pub(super) fn is_identity(&self) -> bool {
        matches!(
            self,
            Change::Brand(_) | Change::Material(_) | Change::Product(_) | Change::Color(_)
        )
    }
}

/// The changes a correction makes to one record.
pub type Fields = Vec<Change>;

/// The Rollcall Filament Database's corrections, by the id of the record
/// they fix (as [`Entry::id`] has it).
#[derive(Debug, Default)]
pub struct Corrections {
    /// Renames, applied before records are matched.
    pub identity: HashMap<String, Fields>,
    /// Everything else, applied to a search's results.
    pub specs: HashMap<String, Fields>,
}

/// A number of degrees, mm/s or minutes, rounded.
pub(super) fn whole(v: f64) -> Option<i32> {
    (v.is_finite() && v.abs() < 1e6).then(|| v.round() as i32)
}

pub(super) fn range(r: Option<Range>) -> (Option<i32>, Option<i32>) {
    let [lo, hi] = r.unwrap_or_default();
    (lo.and_then(whole), hi.and_then(whole))
}

/// What a correction's `fields` key and value change, or None for a field
/// Rollcall's catalog doesn't hold (or a value it can't read).
pub(super) fn changes(key: &str, value: &serde_json::Value) -> Option<Vec<Change>> {
    let text = || value.as_str().map(|s| s.trim().to_string());
    let number = || value.as_f64();
    let pair = || {
        serde_json::from_value::<Range>(value.clone())
            .ok()
            .map(Some)
            .map(range)
    };
    let one = |c: Option<Change>| c.map(|c| vec![c]);
    match key {
        "brand" => one(text().filter(|s| !s.is_empty()).map(Change::Brand)),
        "material" => one(text().filter(|s| !s.is_empty()).map(Change::Material)),
        "product" => one(text().map(Change::Product)),
        "color" => one(text().filter(|s| !s.is_empty()).map(Change::Color)),
        "color_hex" => one(value.as_str().and_then(ofd_hex).map(Change::ColorHex)),
        "color_hexes" => {
            let hexes: Vec<String> = value
                .as_array()?
                .iter()
                .filter_map(|h| h.as_str().and_then(ofd_hex))
                .collect();
            one((!hexes.is_empty()).then_some(Change::ColorHexes(hexes)))
        }
        "multi_color" => one(serde_json::from_value(value.clone())
            .ok()
            .map(Change::MultiColor)),
        "finish" => one(serde_json::from_value(value.clone())
            .ok()
            .map(Change::Finish)),
        "nozzle_temp_c" => one(pair().map(|(a, b)| Change::NozzleTemp(a, b))),
        "bed_temp_c" => one(pair().map(|(a, b)| Change::BedTemp(a, b))),
        "print_speed_mm_s" => one(pair().map(|(a, b)| Change::PrintSpeed(a, b))),
        "drying.temp_c" => one(number().and_then(whole).map(Change::DryingTemp)),
        "drying.time_min" => one(number().and_then(whole).map(Change::DryingTime)),
        "drying" => {
            let d: Drying = serde_json::from_value(value.clone()).ok()?;
            let list: Vec<Change> = [
                d.temp_c.and_then(whole).map(Change::DryingTemp),
                d.time_min.and_then(whole).map(Change::DryingTime),
            ]
            .into_iter()
            .flatten()
            .collect();
            (!list.is_empty()).then_some(list)
        }
        "density_g_cm3" => one(number().map(Change::Density)),
        "td_value" => one(number().map(Change::Td)),
        "discontinued" => one(value.as_bool().map(Change::Discontinued)),
        _ => {
            // sizes[1000,1.75].empty_spool_g
            let (size, field) = key.strip_prefix("sizes[")?.split_once("].")?;
            let (w, d) = size.split_once(',')?;
            let (weight_g, diameter_mm) = (w.trim().parse().ok()?, d.trim().parse().ok()?);
            let change = match field {
                "weight_g" => SizeChange::Weight(number().filter(|w| *w > 0.0)?),
                "empty_spool_g" => SizeChange::Tare(number().filter(|w| *w >= 0.0)?),
                "discontinued" => SizeChange::Discontinued(value.as_bool()?),
                _ => return None,
            };
            one(Some(Change::Size {
                weight_g,
                diameter_mm,
                change,
            }))
        }
    }
}

/// Applies a correction's changes to an entry.
pub(super) fn apply(e: &mut Entry, changes: &[Change]) {
    let (mut renamed, mut resized) = (false, false);
    for c in changes {
        match c {
            Change::Brand(v) => e.brand_name = v.clone(),
            Change::Material(v) => {
                let code = materials::from_text(v).unwrap_or_else(|| v.to_uppercase());
                // SpoolmanDB's keys use the code, the others the name.
                e.key_material = match e.source {
                    Source::SpoolmanDb => code.clone(),
                    Source::Ofd | Source::Rollcall => v.clone(),
                };
                // SpoolmanDB's product is its material as written, which
                // its key reads a "+" from.
                if e.source == Source::SpoolmanDb {
                    e.product_name = v.clone();
                }
                e.material_code = code;
            }
            Change::Product(v) => e.product_name = v.clone(),
            Change::Color(v) => e.color_name = v.clone(),
            Change::ColorHex(h) => {
                if e.color_hexes.len() > 1 {
                    e.color_hexes[0] = h.clone();
                } else {
                    e.color_hexes = vec![h.clone()];
                }
                e.color_hex = Some(h.clone());
            }
            Change::ColorHexes(hexes) => {
                let names = [Some(e.product_name.as_str()), Some(e.color_name.as_str())];
                let (hex, hexes, multi) = colors_of(hexes.clone(), e.multi_color, &names);
                (e.color_hex, e.color_hexes, e.multi_color) = (hex, hexes, multi);
            }
            Change::MultiColor(m) => e.multi_color = Some(*m),
            Change::Finish(f) => e.finish = Some(*f),
            Change::NozzleTemp(a, b) => (e.nozzle_temp_min_c, e.nozzle_temp_max_c) = (*a, *b),
            Change::BedTemp(a, b) => (e.bed_temp_min_c, e.bed_temp_max_c) = (*a, *b),
            Change::PrintSpeed(a, b) => (e.print_speed_min_mm_s, e.print_speed_max_mm_s) = (*a, *b),
            Change::DryingTemp(t) => e.drying_temp_c = Some(*t),
            Change::DryingTime(t) => e.drying_time_min = Some(*t),
            Change::Density(d) => e.density_g_cm3 = Some(*d),
            Change::Td(t) => e.td_value = Some(*t),
            Change::Discontinued(d) => e.discontinued = *d,
            Change::Size {
                weight_g,
                diameter_mm,
                change,
            } => {
                let Some(s) = e
                    .sizes
                    .iter_mut()
                    .find(|s| s.weight_g == *weight_g && s.diameter_mm == *diameter_mm)
                else {
                    continue;
                };
                match change {
                    SizeChange::Weight(w) => s.weight_g = *w,
                    SizeChange::Tare(t) => s.tare_g = Some(*t),
                    SizeChange::Discontinued(d) => s.discontinued = *d,
                }
                resized = true;
            }
        }
        renamed |= c.is_identity();
    }
    if e.color_hexes.len() < 2 {
        e.multi_color = None;
    }
    if resized {
        sort_sizes(&mut e.sizes);
    }
    if renamed {
        e.index();
    }
}
