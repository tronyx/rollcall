//! What a print uses, from the 3MF a Bambu Lab printer prints: the sliced
//! plate's G-code holds the same comments the slicer script reads. When it
//! doesn't, `Metadata/slice_info.config` has the grams per filament.

use crate::gcode::{self, SlicedPrint, SlotUsage};
use regex::Regex;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::{
    io::{BufRead, Cursor, Read, Seek},
    str::FromStr,
    sync::LazyLock,
};

/// The plate number from the printer's `gcode_file`, like
/// `/data/Metadata/plate_2.gcode`.
pub fn plate_from(gcode_file: &str) -> Option<u32> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"plate_(\d+)\.gcode").unwrap());
    RE.captures(gcode_file)?.get(1)?.as_str().parse().ok()
}

/// How much of a 3MF is unpacked to read it, all its files together. A
/// 3MF is a ZIP, and a small one can be made to unpack to any size.
pub const MAX_UNPACKED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// A settings file inside is read whole, so it's at most this big. Real
/// ones run from a few kilobytes to a few megabytes.
const MAX_SETTINGS_BYTES: u64 = 32 * 1024 * 1024;
/// The most files a 3MF holds.
const MAX_ENTRIES: usize = 20_000;
/// The most plates looked at.
pub const MAX_PLATES: usize = 64;
/// One XML tag is at most this long; a longer one isn't read.
const MAX_TAG_BYTES: u64 = 1024 * 1024;

/// Counts what's read through it.
struct Counted<R> {
    inner: R,
    read: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}

/// A 3MF being read, with a limit on how much is unpacked from it in all.
/// The files inside are read as they unpack and never held whole, apart
/// from the small settings files.
pub struct Archive<R> {
    zip: zip::ZipArchive<R>,
    /// How much more may be unpacked.
    left: u64,
    /// `Metadata/slice_info.config`, once read.
    info: Option<Option<String>>,
}

impl<R: Read + Seek> Archive<R> {
    /// None when it isn't a ZIP, or holds more files than a 3MF does.
    pub fn open(file: R) -> Option<Self> {
        Self::within(file, MAX_UNPACKED_BYTES)
    }

    fn within(file: R, left: u64) -> Option<Self> {
        let zip = zip::ZipArchive::new(file).ok()?;
        (zip.len() <= MAX_ENTRIES).then_some(Self {
            zip,
            left,
            info: None,
        })
    }

    /// The names of the files inside.
    pub fn names(&self) -> Vec<String> {
        self.zip
            .file_names()
            .filter_map(Result::ok)
            .map(|n| n.into_owned())
            .collect()
    }

    /// Unpacks the file `name` through `read`, up to `limit` bytes and what
    /// is left of the whole 3MF's limit. None when it isn't there, can't be
    /// read, or is cut off by a limit: half a file isn't taken for all of it.
    fn unpack<T>(
        &mut self,
        name: &str,
        limit: u64,
        read: impl FnOnce(&mut dyn Read) -> Option<T>,
    ) -> Option<T> {
        let file = self.zip.by_name(name).ok()?;
        let allowed = limit.min(self.left);
        let mut counted = Counted {
            inner: file.take(allowed.saturating_add(1)),
            read: 0,
        };
        let out = read(&mut counted);
        self.left = self.left.saturating_sub(counted.read);
        if counted.read > allowed {
            return None;
        }
        out
    }

    /// A settings file, whole.
    pub fn text(&mut self, name: &str) -> Option<String> {
        self.unpack(name, MAX_SETTINGS_BYTES, |r| {
            let mut s = String::new();
            r.read_to_string(&mut s).ok()?;
            Some(s)
        })
    }

    /// The lines of a plate's G-code that say what it uses.
    fn gcode(&mut self, name: &str) -> Option<String> {
        self.unpack(name, u64::MAX, |r| gcode::read_comments(r).ok())
    }

    /// Reads an XML file one tag at a time: `each` gets a tag with the text
    /// before it. A model's mesh is millions of short tags, so this reads a
    /// file of any size in little memory.
    pub fn tags(&mut self, name: &str, mut each: impl FnMut(&str)) -> Option<()> {
        self.unpack(name, u64::MAX, |r| {
            let mut r = std::io::BufReader::with_capacity(256 * 1024, r);
            let mut tag = Vec::new();
            loop {
                tag.clear();
                let n = (&mut r)
                    .take(MAX_TAG_BYTES)
                    .read_until(b'>', &mut tag)
                    .ok()?;
                if n == 0 {
                    return Some(());
                }
                if tag.last() == Some(&b'>') {
                    each(&String::from_utf8_lossy(&tag));
                }
            }
        })
    }

    fn slice_info(&mut self) -> Option<String> {
        if self.info.is_none() {
            self.info = Some(self.text("Metadata/slice_info.config"));
        }
        self.info.clone().flatten()
    }

    /// The plates `Metadata/slice_info.config` lists, by number.
    pub fn listed_plates(&mut self) -> Vec<u32> {
        static INDEX: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"key="index"\s+value="(\d+)""#).unwrap());
        self.slice_info()
            .map(|s| {
                INDEX
                    .captures_iter(&s)
                    .filter_map(|c| c.get(1)?.as_str().parse().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The print on `plate` (or the only plate).
    pub fn plate(&mut self, plate: Option<u32>) -> Option<SlicedPrint> {
        let gcodes: Vec<String> = self
            .names()
            .into_iter()
            .filter(|n| n.starts_with("Metadata/plate_") && n.ends_with(".gcode"))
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
        let objects = self
            .slice_info()
            .and_then(|info| objects_on(plate_body(&info, plate)));
        if let Some(text) = name.and_then(|n| self.gcode(&n)) {
            let mut sliced = gcode::parse(&text);
            if !sliced.slots.is_empty() {
                sliced.objects = objects;
                return Some(sliced);
            }
        }
        let info = self.slice_info()?;
        let profiles = self
            .text("Metadata/project_settings.config")
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get("filament_settings_id").cloned())
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
            .unwrap_or_default();
        let mut sliced = from_slice_info(&info, plate, &profiles);
        sliced.objects = objects;
        (!sliced.slots.is_empty()).then_some(sliced)
    }
}

/// The print in a 3MF, for `plate` (or its only plate).
pub fn parse(bytes: &[u8], plate: Option<u32>) -> Option<SlicedPrint> {
    Archive::open(Cursor::new(bytes))?.plate(plate)
}

/// What a 3MF holds, for the log when no filament amounts are found in it.
pub fn describe(bytes: &[u8]) -> String {
    let Some(zip) = Archive::open(Cursor::new(bytes)) else {
        return "not a readable 3MF".into();
    };
    let names: Vec<String> = zip
        .names()
        .into_iter()
        .filter(|n| n.starts_with("Metadata/"))
        .take(40)
        .collect();
    format!("its Metadata files: {names:?}")
}

fn attr(tag: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

/// What `Metadata/slice_info.config` says about `plate` (or its only
/// plate): the text of its `<plate>` element, or "" when there's no telling.
fn plate_body(xml: &str, plate: Option<u32>) -> &str {
    let plates: Vec<&str> = xml
        .split("<plate>")
        .skip(1)
        .map(|p| p.split("</plate>").next().unwrap_or(p))
        .collect();
    plates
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
        .unwrap_or("")
}

/// How many objects a plate prints, from its `<object identify_id=".."
/// name=".." skipped="false"/>` tags. None when it lists none.
fn objects_on(body: &str) -> Option<i32> {
    let n = TAG
        .find_iter(body)
        .map(|m| m.as_str())
        .filter(|t| t.starts_with("<object ") && attr(t, "skipped").as_deref() != Some("true"))
        .count();
    i32::try_from(n).ok().filter(|n| *n > 0)
}

/// `<plate><metadata key="index" value="1"/> … <filament id="1" type="PLA"
/// color="#FFFFFF" used_m="1.2" used_g="3.4"/></plate>`.
fn from_slice_info(xml: &str, plate: Option<u32>, profiles: &[String]) -> SlicedPrint {
    let client = TAG
        .find_iter(xml)
        .map(|m| m.as_str())
        .find(|t| t.contains("X-BBL-Client-Version"))
        .and_then(|t| attr(t, "value"));
    let body = plate_body(xml, plate);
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
        ..Default::default()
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
    Archive::open(Cursor::new(bytes))
        .map(|mut zip| zip.project_plates())
        .unwrap_or_default()
}

impl<R: Read + Seek> Archive<R> {
    /// See [`project_plates`].
    pub fn project_plates(&mut self) -> Vec<(u32, Vec<ProjectFilament>)> {
        project_plates_in(self)
    }

    /// What the 3MF was set up to print on.
    pub fn print_settings(&mut self) -> PrintSettings {
        print_settings_in(self)
    }
}

/// What a 3MF was set up to print on, from the slicer's project settings.
/// Each is None when the file doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintSettings {
    /// Like `Bambu Lab X1 Carbon`.
    pub printer: Option<String>,
    /// Like `0.4`.
    pub nozzle_mm: Option<String>,
    /// Like `0.2`.
    pub layer_mm: Option<String>,
    /// Like `Textured PEI Plate`.
    pub bed_type: Option<String>,
}

pub fn print_settings(bytes: &[u8]) -> PrintSettings {
    Archive::open(Cursor::new(bytes))
        .map(|mut z| z.print_settings())
        .unwrap_or_default()
}

fn print_settings_in<R: Read + Seek>(zip: &mut Archive<R>) -> PrintSettings {
    // Bambu Studio and OrcaSlicer keep them as JSON, each a string or a
    // list (one per extruder); PrusaSlicer as `; key = value` lines.
    let settings: HashMap<String, String> = if let Some(json) = zip
        .text("Metadata/project_settings.config")
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    {
        json.as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| {
                        let s = v.as_str().or_else(|| v.as_array()?.first()?.as_str())?;
                        Some((k.clone(), s.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else if let Some(ini) = zip
        .text("Metadata/Slic3r_PE.config")
        .or_else(|| zip.text("Metadata/PrusaSlicer.config"))
    {
        ini.lines()
            .filter_map(|l| {
                let (k, v) = l.trim_start_matches(';').split_once('=')?;
                let first = v.split(',').next().unwrap_or_default();
                Some((k.trim().to_string(), first.trim().to_string()))
            })
            .collect()
    } else {
        return PrintSettings::default();
    };
    let get = |key: &str| settings.get(key).cloned();
    let text = |key: &str| {
        get(key)
            .map(|v| v.trim().chars().take(100).collect::<String>())
            .filter(|v| !v.is_empty())
    };
    // `0.40` is 0.4; anything that isn't a sensible size is left out.
    let mm = |key: &str| {
        let n: f64 = text(key)?.parse().ok()?;
        (n > 0.0 && n < 10.0).then(|| {
            let s = format!("{n:.3}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        })
    };
    static NOZZLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s+\S*\d+(\.\d+)?\s*(mm\s*)?nozzle\s*$").unwrap());
    let preset = text("printer_settings_id").map(|p| NOZZLE.replace(&p, "").trim().to_string());
    // PrusaSlicer's printer_model is a code (`MK4S`); its preset reads better.
    let prusa = zip
        .names()
        .iter()
        .any(|n| n.ends_with("Slic3r_PE.config") || n.ends_with("PrusaSlicer.config"));
    let printer = if prusa {
        preset.clone().or_else(|| text("printer_model"))
    } else {
        text("printer_model").or(preset)
    };
    PrintSettings {
        printer: printer.filter(|p| !p.is_empty()),
        nozzle_mm: mm("nozzle_diameter"),
        layer_mm: mm("layer_height"),
        bed_type: text("curr_bed_type"),
    }
}

fn project_plates_in<R: Read + Seek>(zip: &mut Archive<R>) -> Vec<(u32, Vec<ProjectFilament>)> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    let Some(settings) = zip
        .text("Metadata/project_settings.config")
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
    let painted = painted_objects(zip);
    let Some(settings_xml) = zip.text("Metadata/model_settings.config") else {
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
    plates.truncate(MAX_PLATES);
    plates
}

/// The filaments painted onto each object of a 3MF, by the object's id in
/// `3D/3dmodel.model`. Bambu Studio and OrcaSlicer keep an object's mesh in
/// its own file under `3D/Objects/`, which the object points to.
fn painted_objects<R: Read + Seek>(
    zip: &mut Archive<R>,
) -> std::collections::HashMap<String, Vec<i16>> {
    static PAINT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"paint_color="([0-9A-Fa-f]+)""#).unwrap());
    static PATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?:p:)?path="/?([^"]+)""#).unwrap());
    // A mesh is read a tag at a time, and most tags are a vertex or an
    // unpainted triangle: a look for the word comes before the pattern.
    let painted_in = |text: &str, out: &mut Vec<i16>| {
        if text.contains("paint_color") {
            out.extend(
                PAINT
                    .captures_iter(text)
                    .flat_map(|c| paint_states(c.get(1).map_or("", |m| m.as_str()))),
            );
            out.sort_unstable();
            out.dedup();
        }
    };
    let names: Vec<String> = zip
        .names()
        .into_iter()
        .filter(|n| n.starts_with("3D/Objects/") && n.ends_with(".model"))
        .collect();
    let mut files: std::collections::HashMap<String, Vec<i16>> = Default::default();
    for n in names {
        let mut found = Vec::new();
        zip.tags(&n, |tag| painted_in(tag, &mut found));
        if !found.is_empty() {
            files.insert(n, found);
        }
    }
    let mut out = std::collections::HashMap::new();
    // The object being read: its id and what's painted onto it so far.
    let mut object: Option<(String, Vec<i16>)> = None;
    let mut done = |object: &mut Option<(String, Vec<i16>)>| {
        if let Some((id, found)) = object.take()
            && !found.is_empty()
        {
            out.insert(id, found);
        }
    };
    zip.tags("3D/3dmodel.model", |piece| {
        let tag = piece.rfind('<').map_or(piece, |i| &piece[i..]);
        if tag.starts_with("<object ") {
            done(&mut object);
            object = attr(tag, "id").map(|id| (id, Vec::new()));
        } else if tag.starts_with("</object") {
            done(&mut object);
        }
        if let Some((_, found)) = &mut object {
            painted_in(piece, found);
            if piece.contains("path=") {
                for c in PATH.captures_iter(piece) {
                    if let Some(more) = c.get(1).and_then(|p| files.get(p.as_str())) {
                        found.extend(more.iter().copied());
                    }
                }
            }
        }
    });
    done(&mut object);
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
    <object identify_id="101" name="Cube" skipped="false" />
    <filament id="1" tray_info_idx="GFA00" type="PLA" color="#FFFFFF" used_m="1.10" used_g="3.30" />
  </plate>
  <plate>
    <metadata key="index" value="2"/>
    <metadata key="prediction" value="6301"/>
    <object identify_id="201" name="Earring" skipped="false" />
    <object identify_id="215" name="Earring" skipped="false" />
    <object identify_id="229" name="Earring" skipped="false" />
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
        // The plate's G-code is read, and slice_info still counts its objects.
        assert_eq!(p.objects, Some(3));
    }

    #[test]
    fn counts_the_objects_on_a_plate() {
        let info = r#"<config><plate><metadata key="index" value="4"/>
            <object identify_id="1" name="A" skipped="false" />
            <object identify_id="2" name="B" skipped="true" />
            <object identify_id="3" name="C" />
            </plate></config>"#;
        assert_eq!(objects_on(plate_body(info, Some(4))), Some(2));
        // The only plate, asked for without a number.
        assert_eq!(objects_on(plate_body(info, None)), Some(2));
        // A plate that lists no objects says nothing.
        let none = r#"<config><plate><metadata key="index" value="1"/></plate></config>"#;
        assert_eq!(objects_on(plate_body(none, Some(1))), None);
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
        // The objects on the plate asked for, not the other one.
        assert_eq!(p.objects, Some(3));
        assert_eq!(parse(&file, Some(1)).unwrap().objects, Some(1));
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

    #[test]
    fn a_big_mesh_and_a_big_plate_are_read_in_passing() {
        // 40 MB of mesh with one painted triangle at its end, in the main
        // file and in an object's own, and a 40 MB plate.
        let mesh = format!(
            "<mesh>{}<triangle v1=\"0\" paint_color=\"8\"/></mesh>",
            r#"<vertex x="10.5" y="20.25" z="0.2"/>"#.repeat(1_100_000)
        );
        let main = format!(
            r#"<model><resources><object id="2" type="model">{mesh}</object>
            <object id="5" type="model"><components>
            <component p:path="/3D/Objects/lid.model" objectid="1"/></components></object>
            </resources></model>"#
        );
        let lid = mesh.replace("paint_color=\"8\"", "paint_color=\"0C\"");
        let gcode = format!(
            "{}; filament used [g] = 12.5\n",
            "G1 X10.000 Y10.000 E0.01234\n".repeat(1_400_000)
        );
        let file = zip(&[
            ("Metadata/project_settings.config", PROJECT),
            ("Metadata/model_settings.config", MODEL_SETTINGS),
            ("3D/3dmodel.model", &main),
            ("3D/Objects/lid.model", &lid),
            ("Metadata/plate_1.gcode", &gcode),
        ]);
        let plates = project_plates(&file);
        assert_eq!(slots(&plates[0]), vec![1, 2, 3]);
        assert_eq!(slots(&plates[1]), vec![2, 3]);
        assert_eq!(
            parse(&file, Some(1)).unwrap().slots[0].grams.to_string(),
            "12.5"
        );
    }

    #[test]
    fn a_zip_bomb_is_not_unpacked() {
        // A settings file that unpacks to far more than any is.
        let big = " ".repeat(MAX_SETTINGS_BYTES as usize + 1024);
        let file = zip(&[
            ("Metadata/slice_info.config", &big),
            ("Metadata/project_settings.config", &big),
        ]);
        assert!(file.len() < 1024 * 1024, "it's small while packed");
        assert!(parse(&file, None).is_none());
        assert!(project_plates(&file).is_empty());

        // All the files together stop at the 3MF's limit: the plate's
        // G-code is cut off, so it isn't taken for a whole print.
        let gcode = format!("; filament used [g] = 12.5\n{}", "G1 X1\n".repeat(200_000));
        let file = zip(&[("Metadata/plate_1.gcode", &gcode)]);
        assert!(parse(&file, Some(1)).is_some());
        let mut cut = Archive::within(Cursor::new(file.as_slice()), 64 * 1024).unwrap();
        assert!(cut.plate(Some(1)).is_none());
        assert_eq!(cut.left, 0);
        // And nothing more is unpacked after that.
        assert!(cut.text("Metadata/plate_1.gcode").is_none());

        // More files than a 3MF has.
        let names: Vec<String> = (0..=MAX_ENTRIES).map(|i| format!("f{i}")).collect();
        let many: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
        let file = zip(&many);
        assert!(Archive::open(Cursor::new(file.as_slice())).is_none());
        assert_eq!(describe(&file), "not a readable 3MF");
        assert!(parse(&file, None).is_none());
    }

    #[test]
    fn reads_what_a_3mf_was_set_up_for() {
        // Bambu Studio and OrcaSlicer: the project settings, as JSON.
        let bambu = zip(&[(
            "Metadata/project_settings.config",
            r#"{"printer_model": "Bambu Lab X1 Carbon",
                "printer_settings_id": "Bambu Lab X1 Carbon 0.4 nozzle",
                "nozzle_diameter": ["0.40"], "layer_height": "0.20",
                "curr_bed_type": "Textured PEI Plate"}"#,
        )]);
        assert_eq!(
            print_settings(&bambu),
            PrintSettings {
                printer: Some("Bambu Lab X1 Carbon".into()),
                nozzle_mm: Some("0.4".into()),
                layer_mm: Some("0.2".into()),
                bed_type: Some("Textured PEI Plate".into()),
            }
        );
        // Without a printer model, the printer preset's name, less its nozzle.
        let orca = zip(&[(
            "Metadata/project_settings.config",
            r#"{"printer_settings_id": "Voron 2.4 350 0.6 nozzle",
                "nozzle_diameter": "0.6", "layer_height": "0.3"}"#,
        )]);
        let got = print_settings(&orca);
        assert_eq!(got.printer.as_deref(), Some("Voron 2.4 350"));
        assert_eq!(got.nozzle_mm.as_deref(), Some("0.6"));
        assert_eq!(got.bed_type, None);
        // PrusaSlicer: `; key = value` lines.
        let prusa = zip(&[(
            "Metadata/Slic3r_PE.config",
            "; generated by PrusaSlicer 2.8.1\n; layer_height = 0.15\n\
             ; nozzle_diameter = 0.4,0.4\n; printer_model = MK4S\n\
             ; printer_settings_id = Original Prusa MK4S HF0.4 nozzle\n",
        )]);
        assert_eq!(
            print_settings(&prusa),
            PrintSettings {
                printer: Some("Original Prusa MK4S".into()),
                nozzle_mm: Some("0.4".into()),
                layer_mm: Some("0.15".into()),
                bed_type: None,
            }
        );
        // Nothing to go on, or nonsense.
        assert_eq!(
            print_settings(&zip(&[("3D/3dmodel.model", "<model/>")])),
            PrintSettings::default()
        );
        let odd = zip(&[(
            "Metadata/project_settings.config",
            r#"{"printer_model": "  ", "nozzle_diameter": ["wide"], "layer_height": "-1"}"#,
        )]);
        assert_eq!(print_settings(&odd), PrintSettings::default());
        assert_eq!(print_settings(b"not a zip"), PrintSettings::default());
    }
}
