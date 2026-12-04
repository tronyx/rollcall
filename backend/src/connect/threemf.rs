//! What a print uses, from the 3MF a Bambu Lab printer prints: the sliced
//! plate's G-code holds the same comments the slicer script reads. When it
//! doesn't, `Metadata/slice_info.config` has the grams per filament.

use crate::gcode::{self, SlicedPrint, SlotUsage};
use regex::Regex;
use rust_decimal::Decimal;
use std::{
    io::{Cursor, Read},
    str::FromStr,
    sync::LazyLock,
};

/// The plate number from the printer's `gcode_file`, like
/// `/data/Metadata/plate_2.gcode`.
pub fn plate_from(gcode_file: &str) -> Option<u32> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"plate_(\d+)\.gcode").unwrap());
    RE.captures(gcode_file)?.get(1)?.as_str().parse().ok()
}

fn read(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

/// The print in a 3MF, for `plate` (or its only plate).
pub fn parse(bytes: &[u8], plate: Option<u32>) -> Option<SlicedPrint> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let gcodes: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("Metadata/plate_") && n.ends_with(".gcode"))
        .map(|n| n.into_owned())
        .collect();
    let name = match plate {
        Some(p)
            if gcodes
                .iter()
                .any(|n| *n == format!("Metadata/plate_{p}.gcode")) =>
        {
            Some(format!("Metadata/plate_{p}.gcode"))
        }
        _ if gcodes.len() == 1 => gcodes.first().cloned(),
        _ => None,
    };
    if let Some(text) = name.and_then(|n| read(&mut zip, &n)) {
        let sliced = gcode::parse(&text);
        if !sliced.slots.is_empty() {
            return Some(sliced);
        }
    }
    let info = read(&mut zip, "Metadata/slice_info.config")?;
    let profiles = read(&mut zip, "Metadata/project_settings.config")
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("filament_settings_id").cloned())
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default();
    let sliced = from_slice_info(&info, plate, &profiles);
    (!sliced.slots.is_empty()).then_some(sliced)
}

/// What a 3MF holds, for the log when no filament amounts are found in it.
pub fn describe(bytes: &[u8]) -> String {
    let Ok(zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return "not a readable 3MF".into();
    };
    let names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("Metadata/"))
        .map(|n| n.into_owned())
        .collect();
    format!("its Metadata files: {names:?}")
}

fn attr(tag: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

/// `<plate><metadata key="index" value="1"/> … <filament id="1" type="PLA"
/// color="#FFFFFF" used_m="1.2" used_g="3.4"/></plate>`.
fn from_slice_info(xml: &str, plate: Option<u32>, profiles: &[String]) -> SlicedPrint {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    let client = TAG
        .find_iter(xml)
        .map(|m| m.as_str())
        .find(|t| t.contains("X-BBL-Client-Version"))
        .and_then(|t| attr(t, "value"));
    let plates: Vec<&str> = xml.split("<plate>").skip(1).collect();
    let body = plates
        .iter()
        .find(|p| {
            TAG.find_iter(p).any(|t| {
                let t = t.as_str();
                attr(t, "key").as_deref() == Some("index")
                    && attr(t, "value").and_then(|v| v.parse().ok()) == plate
            })
        })
        .or(if plates.len() == 1 {
            plates.first()
        } else {
            None
        })
        .copied()
        .unwrap_or("");
    let mut slots: Vec<SlotUsage> = TAG
        .find_iter(body)
        .map(|m| m.as_str())
        .filter(|t| t.starts_with("<filament "))
        .filter_map(|t| {
            let slot: i16 = attr(t, "id")?.parse().ok()?;
            let grams = Decimal::from_str(&attr(t, "used_g")?).ok()?;
            (slot >= 1 && grams > Decimal::ZERO).then(|| SlotUsage {
                slot,
                grams: grams.round_dp(2),
                profile: profiles
                    .get(slot as usize - 1)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                filament_type: attr(t, "type").filter(|s| !s.is_empty()),
                color_hex: attr(t, "color").and_then(|c| gcode::hex_color(&c)),
            })
        })
        .collect();
    slots.sort_by_key(|s| s.slot);
    SlicedPrint {
        slicer: client.map(|v| format!("BambuStudio {v}")),
        printer: None,
        slots,
        duration_s: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut out);
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        out.into_inner()
    }

    const INFO: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <header>
    <header_item key="X-BBL-Client-Type" value="slicer"/>
    <header_item key="X-BBL-Client-Version" value="02.04.00.70"/>
  </header>
  <plate>
    <metadata key="index" value="1"/>
    <filament id="1" tray_info_idx="GFA00" type="PLA" color="#FFFFFF" used_m="1.10" used_g="3.30" />
  </plate>
  <plate>
    <metadata key="index" value="2"/>
    <filament id="1" tray_info_idx="GFA00" type="PLA" color="#FFFFFF" used_m="0.5" used_g="1.50" />
    <filament id="3" tray_info_idx="GFG00" type="PETG" color="#FF0000" used_m="2" used_g="6.25" />
  </plate>
</config>"##;

    #[test]
    fn plates() {
        assert_eq!(plate_from("/data/Metadata/plate_2.gcode"), Some(2));
        assert_eq!(plate_from("Benchy.gcode"), None);
    }

    #[test]
    fn reads_the_plate_gcode() {
        let gcode = "; BambuStudio 02.04.00.70\n; filament: 2\n; total filament weight [g] : 7.5\n\
                     ; CONFIG_BLOCK_START\n; filament_settings_id = \"A\";\"Bambu PETG HF @BBL X1C\"\n\
                     ; filament_type = PLA;PETG\n; filament_colour = #FFFFFF;#00FF00\n; CONFIG_BLOCK_END\n";
        let file = zip(&[
            ("Metadata/plate_1.gcode", "; nothing\n"),
            ("Metadata/plate_2.gcode", gcode),
            ("Metadata/slice_info.config", INFO),
        ]);
        let p = parse(&file, Some(2)).unwrap();
        assert_eq!(p.slots.len(), 1);
        assert_eq!(p.slots[0].slot, 2);
        assert_eq!(p.slots[0].grams, Decimal::new(75, 1));
        assert_eq!(
            p.slots[0].profile.as_deref(),
            Some("Bambu PETG HF @BBL X1C")
        );
        assert_eq!(p.slots[0].color_hex.as_deref(), Some("#00FF00"));
    }

    #[test]
    fn falls_back_to_slice_info() {
        let file = zip(&[
            ("Metadata/slice_info.config", INFO),
            (
                "Metadata/project_settings.config",
                r#"{"filament_settings_id": ["Bambu PLA Basic @BBL X1C", "x", "Generic PETG"]}"#,
            ),
        ]);
        let p = parse(&file, Some(2)).unwrap();
        assert_eq!(p.slicer.as_deref(), Some("BambuStudio 02.04.00.70"));
        let s: Vec<_> = p
            .slots
            .iter()
            .map(|s| (s.slot, s.grams, s.profile.clone(), s.filament_type.clone()))
            .collect();
        assert_eq!(
            s,
            vec![
                (
                    1,
                    Decimal::new(150, 2),
                    Some("Bambu PLA Basic @BBL X1C".into()),
                    Some("PLA".into())
                ),
                (
                    3,
                    Decimal::new(625, 2),
                    Some("Generic PETG".into()),
                    Some("PETG".into())
                ),
            ]
        );
        // Without a plate number and with two plates, there's no telling.
        assert!(parse(&zip(&[("Metadata/slice_info.config", INFO)]), None).is_none());
    }
}
