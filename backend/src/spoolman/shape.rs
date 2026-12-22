//! Spools, filaments and vendors in Spoolman's JSON shapes.

use super::routes::archived;
use super::write::{grams_of_length, tag_json};
use crate::{
    AppState,
    error::AppResult,
    models::{Finish, MultiColor, SpoolView},
    repo::spoolman::{self as store, FilamentExtra, ListedFilament, Numbers},
};
use chrono::{DateTime, SecondsFormat, Utc};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// A filament's density when neither it nor its material has one, to turn
/// a length into grams: PLA's.
pub(super) const DEFAULT_DENSITY: Decimal = Decimal::from_parts(124, 0, 0, false, 2);

// ---------------------------------------------------------------------------
// Spools in Spoolman's shape
// ---------------------------------------------------------------------------

pub(super) fn time(t: DateTime<Utc>) -> Value {
    Value::String(t.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub(super) fn num(d: Decimal) -> Value {
    d.to_f64().map_or(Value::Null, Value::from)
}

/// Puts `key` in `m` unless the value is missing: Spoolman leaves out the
/// fields it has no value for.
pub(super) fn set(m: &mut Map<String, Value>, key: &str, v: Option<Value>) {
    if let Some(v) = v.filter(|v| !v.is_null()) {
        m.insert(key.into(), v);
    }
}

/// A color as Spoolman keeps it: six (or eight) hex digits, no `#`.
pub(super) fn hex(c: &str) -> Option<String> {
    let c = c.trim().trim_start_matches('#').to_ascii_uppercase();
    (matches!(c.len(), 6 | 8) && c.chars().all(|ch| ch.is_ascii_hexdigit())).then_some(c)
}

/// One temperature from a range: its middle, or the end there is.
pub(super) fn temp(lo: Option<i16>, hi: Option<i16>) -> Option<Value> {
    match (lo, hi) {
        (Some(a), Some(b)) => Some(Value::from((i32::from(a) + i32::from(b)) / 2)),
        (Some(t), None) | (None, Some(t)) => Some(Value::from(t)),
        (None, None) => None,
    }
}

/// A finish as the subtype slicers and the U1 name it ("PLA Silk"), as on
/// the OpenSpool tags Rollcall writes.
pub(super) fn variant(finish: Option<Finish>) -> Option<&'static str> {
    use crate::models::Finish::*;
    Some(match finish? {
        Glossy => "Basic",
        Matte => "Matte",
        Silk => "Silk",
        Translucent => "Translucent",
        Sparkle => "Sparkle",
        Glow => "Glow",
        Marble => "Marble",
        Wood => "Wood",
        Carbon => "CF",
    })
}

/// Millimetres of filament in `grams`.
pub(super) fn length_mm(grams: Decimal, s: &SpoolView) -> Option<Value> {
    let per_mm = grams_of_length(
        Decimal::ONE,
        s.diameter_mm,
        s.density_g_cm3.filter(|d| *d > Decimal::ZERO)?,
    )?;
    (per_mm > Decimal::ZERO).then(|| num((grams.max(Decimal::ZERO) / per_mm).round_dp(1)))
}

/// What Spoolman shows of a filament, from a spool's filament or from the
/// filament list, so the two always match.
pub(super) struct FilamentFacts<'a> {
    pub(super) id: Uuid,
    pub(super) registered: Option<DateTime<Utc>>,
    pub(super) brand_id: Uuid,
    pub(super) brand_name: &'a str,
    pub(super) brand_registered: Option<DateTime<Utc>>,
    pub(super) material_code: &'a str,
    pub(super) product_name: Option<&'a str>,
    pub(super) color_name: &'a str,
    pub(super) color_hexes: &'a [String],
    pub(super) color_hex: Option<&'a str>,
    pub(super) multi_color: Option<MultiColor>,
    pub(super) finish: Option<Finish>,
    pub(super) diameter_mm: Decimal,
    pub(super) density_g_cm3: Option<Decimal>,
    pub(super) weight: Option<Decimal>,
    pub(super) spool_weight: Option<Decimal>,
    pub(super) extruder_temp: Option<Value>,
    pub(super) bed_temp: Option<Value>,
}

impl<'a> FilamentFacts<'a> {
    /// A spool's filament. Its weight falls back on the spool's.
    pub(super) fn of_spool(s: &'a SpoolView, extra: Option<&FilamentExtra>) -> Self {
        Self {
            id: s.filament_id,
            registered: extra.map(|e| e.created_at),
            brand_id: s.brand_id,
            brand_name: &s.brand_name,
            brand_registered: extra.map(|e| e.brand_created_at),
            material_code: &s.material_code,
            product_name: s.product_name.as_deref(),
            color_name: &s.color_name,
            color_hexes: &s.color_hexes,
            color_hex: s.color_hex.as_deref(),
            multi_color: s.multi_color,
            finish: s.finish,
            diameter_mm: s.diameter_mm,
            density_g_cm3: s.density_g_cm3,
            weight: Some(
                extra
                    .and_then(|e| e.nominal_weight_g)
                    .unwrap_or(s.spool_weight_g),
            ),
            spool_weight: extra.and_then(|e| e.typical_tare_g).or(s.tare_weight_g),
            extruder_temp: extra.and_then(|e| temp(e.nozzle_temp_min_c, e.nozzle_temp_max_c)),
            bed_temp: extra.and_then(|e| temp(e.bed_temp_min_c, e.bed_temp_max_c)),
        }
    }

    /// A filament from the list, with its colors worked out in `colors`.
    pub(super) fn listed(f: &'a ListedFilament, colors: &'a [String]) -> Self {
        Self {
            id: f.id,
            registered: Some(f.created_at),
            brand_id: f.brand_id,
            brand_name: &f.brand_name,
            brand_registered: Some(f.brand_created_at),
            material_code: &f.material_code,
            product_name: f.product_name.as_deref(),
            color_name: &f.color_name,
            color_hexes: colors,
            color_hex: f.color_hex.as_deref(),
            multi_color: f.multi_color,
            finish: f.finish,
            diameter_mm: f.diameter_mm,
            density_g_cm3: f.density_g_cm3,
            weight: f.nominal_weight_g,
            spool_weight: f.typical_tare_g,
            extruder_temp: temp(f.nozzle_temp_min_c, f.nozzle_temp_max_c),
            bed_temp: temp(f.bed_temp_min_c, f.bed_temp_max_c),
        }
    }
}

/// A brand as Spoolman shows a vendor.
pub(super) fn vendor_json(f: &FilamentFacts, n: &Numbers) -> Value {
    let mut vendor = Map::new();
    set(
        &mut vendor,
        "id",
        n.vendors.get(&f.brand_id).map(|i| json!(i)),
    );
    set(&mut vendor, "registered", f.brand_registered.map(time));
    vendor.insert("name".into(), json!(f.brand_name));
    vendor.insert("extra".into(), json!({}));
    Value::Object(vendor)
}

pub(super) fn filament_json(f: &FilamentFacts, n: &Numbers) -> Value {
    let mut m = Map::new();
    set(&mut m, "id", n.filaments.get(&f.id).map(|i| json!(i)));
    set(&mut m, "registered", f.registered.map(time));
    let name = match f.product_name {
        Some(p) if !p.trim().is_empty() => format!("{} {}", p.trim(), f.color_name),
        _ => f.color_name.to_string(),
    };
    m.insert("name".into(), json!(name.trim()));
    m.insert("vendor".into(), vendor_json(f, n));
    m.insert("material".into(), json!(f.material_code));
    m.insert(
        "density".into(),
        num(f
            .density_g_cm3
            .filter(|d| *d > Decimal::ZERO)
            .unwrap_or(DEFAULT_DENSITY)),
    );
    m.insert("diameter".into(), num(f.diameter_mm));
    set(&mut m, "weight", f.weight.map(num));
    set(&mut m, "spool_weight", f.spool_weight.map(num));
    set(&mut m, "settings_extruder_temp", f.extruder_temp.clone());
    set(&mut m, "settings_bed_temp", f.bed_temp.clone());
    let colors: Vec<String> = f.color_hexes.iter().filter_map(|c| hex(c)).collect();
    set(
        &mut m,
        "color_hex",
        colors
            .first()
            .cloned()
            .or_else(|| f.color_hex.and_then(hex))
            .map(Value::String),
    );
    if colors.len() > 1 {
        m.insert("multi_color_hexes".into(), json!(colors.join(",")));
        set(
            &mut m,
            "multi_color_direction",
            f.multi_color.map(|c| {
                json!(match c {
                    MultiColor::Coextruded => "coaxial",
                    MultiColor::Gradient => "longitudinal",
                })
            }),
        );
    }
    let mut fextra = Map::new();
    if let Some(v) = variant(f.finish) {
        fextra.insert("variant".into(), json!(Value::String(v.into()).to_string()));
    }
    m.insert("extra".into(), Value::Object(fextra));
    // Spoolman 0.27 can tag a filament itself; Rollcall tags spools only.
    m.insert("tags".into(), json!([]));
    Value::Object(m)
}

/// One spool as Spoolman shows it. An entry of several spools is shown as
/// one, with its totals.
pub(super) fn spool_json(
    s: &SpoolView,
    n: &Numbers,
    extra: Option<&FilamentExtra>,
    last_used: Option<DateTime<Utc>>,
    tag_times: &HashMap<(Uuid, String), DateTime<Utc>>,
) -> Option<Value> {
    let id = *n.spools.get(&s.id)?;
    let used = (s.initial_weight_g - s.remaining_weight_g).max(Decimal::ZERO);
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("registered".into(), time(s.created_at));
    set(&mut m, "first_used", s.opened_at.map(time));
    set(&mut m, "last_used", last_used.map(time));
    m.insert(
        "filament".into(),
        filament_json(&FilamentFacts::of_spool(s, extra), n),
    );
    set(&mut m, "price", s.purchase_price.map(num));
    m.insert("remaining_weight".into(), num(s.remaining_weight_g));
    m.insert("initial_weight".into(), num(s.initial_weight_g));
    set(&mut m, "spool_weight", s.tare_weight_g.map(num));
    m.insert("used_weight".into(), num(used));
    set(
        &mut m,
        "remaining_length",
        length_mm(s.remaining_weight_g, s),
    );
    m.insert(
        "used_length".into(),
        length_mm(used, s).unwrap_or_else(|| json!(0)),
    );
    set(
        &mut m,
        "location",
        s.location_name.clone().map(Value::String),
    );
    set(&mut m, "lot_nr", s.lot_number.clone().map(Value::String));
    set(&mut m, "comment", s.notes.clone().map(Value::String));
    m.insert("archived".into(), json!(archived(s)));
    let mut extra_map = Map::new();
    if !s.tag_uids.is_empty() {
        // Spoolman keeps each extra value as JSON, so the list is a JSON
        // string inside the string, as the U1 firmware writes it.
        extra_map.insert(
            "card_uids".into(),
            json!(Value::String(s.tag_uids.join(",")).to_string()),
        );
        // SpoolSense's field holds one tag: the newest, which its scanner
        // links last and then looks the spool up by.
        if let Some(newest) = s.tag_uids.last() {
            extra_map.insert(
                "nfc_id".into(),
                json!(Value::String(newest.clone()).to_string()),
            );
        }
        // Every tag in Rollcall was linked by someone on purpose: to the
        // scanner, a spool linked by its user, which it never archives or
        // points at another tag on its own.
        extra_map.insert("nfc_link".into(), json!("\"user\""));
    }
    m.insert("extra".into(), Value::Object(extra_map));
    let tags: Vec<Value> = s
        .tag_uids
        .iter()
        .map(|uid| {
            let added = tag_times
                .get(&(s.id, uid.clone()))
                .copied()
                .unwrap_or(s.created_at);
            tag_json(uid, added)
        })
        .collect();
    m.insert("tags".into(), Value::Array(tags));
    Some(Value::Object(m))
}

/// The spools in Spoolman's shape, numbering what has no number yet.
pub(super) async fn shape(s: &AppState, list: &[SpoolView]) -> AppResult<Vec<Value>> {
    let ids: Vec<Uuid> = list.iter().map(|x| x.id).collect();
    let filaments: Vec<Uuid> = list.iter().map(|x| x.filament_id).collect();
    let brands: Vec<Uuid> = list.iter().map(|x| x.brand_id).collect();
    let numbers = store::numbers(&s.pool, &ids, &filaments, &brands).await?;
    let extras: HashMap<Uuid, FilamentExtra> = store::filament_extras(&s.pool, &filaments).await?;
    let last = store::last_used(&s.pool, &ids).await?;
    let tag_times = store::tag_times(&s.pool, &ids).await?;
    Ok(list
        .iter()
        .filter_map(|x| {
            spool_json(
                x,
                &numbers,
                extras.get(&x.filament_id),
                last.get(&x.id).copied(),
                &tag_times,
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_temperatures() {
        assert_eq!(hex("#ff00aa").as_deref(), Some("FF00AA"));
        assert_eq!(hex("nope"), None);
        assert_eq!(temp(Some(190), Some(230)), Some(json!(210)));
        assert_eq!(temp(None, Some(60)), Some(json!(60)));
        assert_eq!(temp(None, None), None);
    }
}
