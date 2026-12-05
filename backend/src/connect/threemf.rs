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
    // The slicer's estimate, in seconds.
    let duration_s = TAG
        .find_iter(body)
        .map(|m| m.as_str())
        .find(|t| t.starts_with("<metadata") && attr(t, "key").as_deref() == Some("prediction"))
        .and_then(|t| attr(t, "value"))
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| *s > 0.0)
        .map(|s| s.round() as i64);
    SlicedPrint {
        slicer: client.map(|v| format!("BambuStudio {v}")),
        printer: None,
        slots,
        duration_s,
    }
}

/// A filament a plate of an unsliced 3MF project is set to print with.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectFilament {
    /// Its number in the project, from 1.
    pub slot: i16,
    pub filament_type: Option<String>,
    pub color_hex: Option<String>,
}

/// What a 3MF project from Bambu Studio or OrcaSlicer that was saved
/// without slicing says each plate prints with: the filaments its objects
/// (and their parts) are set to, by plate. No grams; those come from
/// slicing. Every filament for a plate with painted colors. Empty when the
/// project lists no filaments.
pub fn project_plates(bytes: &[u8]) -> Vec<(u32, Vec<ProjectFilament>)> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    let Some(settings) = read(&mut zip, "Metadata/project_settings.config")
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    else {
        return Vec::new();
    };
    let list = |key: &str| -> Vec<String> {
        settings
            .get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .map(|v| v.as_str().unwrap_or_default().trim().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let types = list("filament_type");
    let colors = list("filament_colour");
    let count = types.len().max(colors.len());
    if count == 0 {
        return Vec::new();
    }
    let filament = |slot: i16| -> Option<ProjectFilament> {
        let i = usize::try_from(slot).ok()?.checked_sub(1)?;
        (i < count).then(|| ProjectFilament {
            slot,
            filament_type: types.get(i).filter(|t| !t.is_empty()).cloned(),
            color_hex: colors.get(i).and_then(|c| gcode::hex_color(c)),
        })
    };
    let all = || (1..=count as i16).filter_map(filament).collect::<Vec<_>>();
    let painted = painted_objects(&mut zip);
    let Some(settings_xml) = read(&mut zip, "Metadata/model_settings.config") else {
        return vec![(1, all())];
    };
    let value_of = |chunk: &str, key: &str| -> Vec<String> {
        TAG.find_iter(chunk)
            .map(|m| m.as_str())
            .filter(|t| t.starts_with("<metadata") && attr(t, "key").as_deref() == Some(key))
            .filter_map(|t| attr(t, "value"))
            .collect()
    };
    // Each object's filaments: its own, and each of its parts'.
    let mut objects: Vec<(String, Vec<i16>)> = Vec::new();
    for chunk in settings_xml.split("<object ").skip(1) {
        let chunk = chunk.split("</object>").next().unwrap_or(chunk);
        let Some(id) = attr(chunk, "id") else {
            continue;
        };
        let mut slots: Vec<i16> = value_of(chunk, "extruder")
            .iter()
            .filter_map(|v| v.parse().ok())
            .filter(|&n: &i16| n >= 1)
            .collect();
        if slots.is_empty() {
            slots.push(1);
        }
        // And the colors painted onto it.
        if let Some(more) = painted.get(&id) {
            slots.extend(more.iter().copied());
        }
        objects.push((id, slots));
    }
    let pick = |ids: &[String]| -> Vec<ProjectFilament> {
        let mut slots: Vec<i16> = objects
            .iter()
            .filter(|(id, _)| ids.is_empty() || ids.contains(id))
            .flat_map(|(_, s)| s.iter().copied())
            .collect();
        if slots.is_empty() {
            slots.push(1);
        }
        slots.sort_unstable();
        slots.dedup();
        slots.into_iter().filter_map(filament).collect()
    };
    let mut plates: Vec<(u32, Vec<ProjectFilament>)> = settings_xml
        .split("<plate>")
        .skip(1)
        .filter_map(|chunk| {
            let chunk = chunk.split("</plate>").next().unwrap_or(chunk);
            let number: u32 = value_of(chunk, "plater_id").first()?.parse().ok()?;
            let ids = value_of(chunk, "object_id");
            // A plate with nothing on it prints nothing.
            (!ids.is_empty()).then(|| (number, pick(&ids)))
        })
        .collect();
    if plates.is_empty() {
        plates.push((1, pick(&[])));
    }
    plates.sort_by_key(|(n, _)| *n);
    plates
}

/// The filaments painted onto each object of a 3MF, by the object's id in
/// `3D/3dmodel.model`. Bambu Studio and OrcaSlicer keep an object's mesh in
/// its own file under `3D/Objects/`, which the object points to.
fn painted_objects(
    zip: &mut zip::ZipArchive<Cursor<&[u8]>>,
) -> std::collections::HashMap<String, Vec<i16>> {
    static PAINT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"paint_color="([0-9A-Fa-f]+)""#).unwrap());
    static PATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?:p:)?path="/?([^"]+)""#).unwrap());
    let painted_in = |text: &str| -> Vec<i16> {
        let mut out: Vec<i16> = PAINT
            .captures_iter(text)
            .flat_map(|c| paint_states(c.get(1).map_or("", |m| m.as_str())))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    let names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("3D/Objects/") && n.ends_with(".model"))
        .map(|n| n.into_owned())
        .collect();
    let files: std::collections::HashMap<String, Vec<i16>> = names
        .into_iter()
        .filter_map(|n| {
            let found = painted_in(&read(zip, &n)?);
            (!found.is_empty()).then_some((n, found))
        })
        .collect();
    let mut out = std::collections::HashMap::new();
    let Some(main) = read(zip, "3D/3dmodel.model") else {
        return out;
    };
    for chunk in main.split("<object ").skip(1) {
        let chunk = chunk.split("</object>").next().unwrap_or(chunk);
        let Some(id) = attr(chunk, "id") else {
            continue;
        };
        let mut found = painted_in(chunk);
        for c in PATH.captures_iter(chunk) {
            if let Some(more) = c.get(1).and_then(|p| files.get(p.as_str())) {
                found.extend(more.iter().copied());
            }
        }
        if !found.is_empty() {
            out.insert(id, found);
        }
    }
    out
}

/// The filaments in a triangle's `paint_color`: a tree of splits written
/// as hex digits, read from the end. A digit whose low two bits are 0 is a
/// leaf with its filament in the high two; 3 there means the next digit
/// holds the filament less 3. 0 is the object's own filament, left out.
fn paint_states(hex: &str) -> Vec<i16> {
    let digits: Vec<i16> = hex
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(16).and_then(|d| i16::try_from(d).ok()))
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < digits.len() {
        let d = digits[i];
        i += 1;
        if d & 3 != 0 {
            continue;
        }
        let mut state = d >> 2;
        if state == 3 {
            let Some(&next) = digits.get(i) else { break };
            i += 1;
            state = next + 3;
        }
        if state > 0 {
            out.push(state);
        }
    }
    out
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
    <metadata key="prediction" value="6301"/>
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
        // The slicer's time estimate, for the plate that has one.
        assert_eq!(p.duration_s, Some(6301));
        assert_eq!(parse(&file, Some(1)).unwrap().duration_s, None);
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

    const PROJECT: &str = r##"{"filament_type": ["PLA", "PETG", "PLA"],
        "filament_colour": ["#FF0000", "#00FF00", "#000000"]}"##;
    const MODEL_SETTINGS: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <object id="2">
    <metadata key="name" value="Body"/>
    <metadata key="extruder" value="1"/>
    <part id="1" subtype="normal_part">
      <metadata key="name" value="Body"/>
    </part>
    <part id="2" subtype="normal_part">
      <metadata key="extruder" value="3"/>
    </part>
  </object>
  <object id="5">
    <metadata key="name" value="Lid"/>
    <metadata key="extruder" value="2"/>
  </object>
  <plate>
    <metadata key="plater_id" value="1"/>
    <model_instance>
      <metadata key="object_id" value="2"/>
      <metadata key="instance_id" value="0"/>
    </model_instance>
  </plate>
  <plate>
    <metadata key="plater_id" value="2"/>
    <model_instance>
      <metadata key="object_id" value="5"/>
    </model_instance>
  </plate>
  <plate>
    <metadata key="plater_id" value="3"/>
  </plate>
</config>"##;

    fn slots(plate: &(u32, Vec<ProjectFilament>)) -> Vec<i16> {
        plate.1.iter().map(|f| f.slot).collect()
    }

    #[test]
    fn reads_painted_colors() {
        assert_eq!(paint_states("4"), vec![1]);
        assert_eq!(paint_states("8"), vec![2]);
        // 3 and up take a second digit.
        assert_eq!(paint_states("0C"), vec![3]);
        assert_eq!(paint_states("1C"), vec![4]);
        // A split triangle (low bits 1-3) and its parts, one unpainted.
        assert_eq!(paint_states("0843"), vec![1, 2]);
    }

    #[test]
    fn reads_an_unsliced_project() {
        let plates = project_plates(&zip(&[
            ("Metadata/project_settings.config", PROJECT),
            ("Metadata/model_settings.config", MODEL_SETTINGS),
            ("3D/3dmodel.model", "<model><triangle v1=\"0\"/></model>"),
        ]));
        // The empty third plate is left out.
        assert_eq!(plates.len(), 2);
        assert_eq!((plates[0].0, slots(&plates[0])), (1, vec![1, 3]));
        assert_eq!(plates[0].1[1].color_hex.as_deref(), Some("#000000"));
        assert_eq!((plates[1].0, slots(&plates[1])), (2, vec![2]));
        assert_eq!(plates[1].1[0].filament_type.as_deref(), Some("PETG"));
        assert_eq!(plates[1].1[0].color_hex.as_deref(), Some("#00FF00"));

        // Colors painted onto the lid's mesh count too.
        let painted = project_plates(&zip(&[
            ("Metadata/project_settings.config", PROJECT),
            ("Metadata/model_settings.config", MODEL_SETTINGS),
            (
                "3D/3dmodel.model",
                r#"<model><resources><object id="5" type="model"><components>
                <component p:path="/3D/Objects/lid.model" objectid="1"/></components></object>
                </resources></model>"#,
            ),
            (
                "3D/Objects/lid.model",
                r#"<triangle v1="0" paint_color="4"/>"#,
            ),
        ]));
        assert_eq!(slots(&painted[0]), vec![1, 3]);
        assert_eq!(slots(&painted[1]), vec![1, 2]);

        // Without model settings, every filament the project lists.
        let bare = project_plates(&zip(&[("Metadata/project_settings.config", PROJECT)]));
        assert_eq!(bare.len(), 1);
        assert_eq!(slots(&bare[0]), vec![1, 2, 3]);

        // Not a project.
        assert!(project_plates(&zip(&[("3D/3dmodel.model", "<model/>")])).is_empty());
    }
}
