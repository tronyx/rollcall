//! Bambu Lab printers on the local network: the printer's MQTT broker
//! (port 8883, user `bblp`, the LAN access code) reports its state on
//! `device/{serial}/report`. Rollcall follows each print from start to end,
//! then reads the grams per filament from the print's 3MF, which it fetches
//! from the printer over FTPS (port 990).

use super::{Live, Tray, dial::Dial, ftps::Ftps, mqtt, ran_out, threemf, tls};
use crate::{
    gcode::SlicedPrint,
    models::{AmsUnit, Fault, Heater, Telemetry},
    tunnel::mux::BoxIo,
};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

pub const MQTT_PORT: u16 = 8883;
pub const FTPS_PORT: u16 = 990;
pub const USER: &str = "bblp";

/// The tray id the printer uses for "no tray".
const NO_TRAY: i16 = 255;

/// What Rollcall needs to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    Started {
        key: String,
        name: String,
        gcode_file: Option<String>,
    },
    Ended {
        key: String,
        name: String,
        gcode_file: Option<String>,
        /// False for a failed or cancelled print.
        finished: bool,
        /// How far it got, 0 to 100.
        percent: u8,
        /// The percent each object skipped while it printed was skipped at,
        /// by the object's id.
        skipped: Vec<u8>,
    },
}

/// The printer's state, built up from its reports. P1 and A1 printers send
/// only what changed, so each report is merged into the last.
#[derive(Debug, Default, Clone)]
pub struct Tracker {
    pub state: Option<String>,
    pub percent: u8,
    pub name: Option<String>,
    pub gcode_file: Option<String>,
    start_time: Option<String>,
    task_id: Option<String>,
    pub trays: Vec<Tray>,
    tray_now: Option<i16>,
    /// The printer's slot for each filament of the print, when it says.
    pub mapping: Vec<i16>,
    /// The trays fed from while the current print ran.
    pub trays_used: BTreeSet<i16>,
    /// The print being followed, and the last one reported as ended.
    current: Option<String>,
    ended: Option<String>,
    /// An end was looked at since connecting. Until then, a finished print
    /// is reported even though Rollcall didn't see it run here, for a print
    /// that ended while Rollcall was down. After that, only a print seen
    /// running ends: the next job's name and id arrive while the printer
    /// still says FINISH, and taking that as the next job's end would leave
    /// its real end looking already reported.
    end_checked: bool,
    best_percent: u8,
    /// The objects skipped in the current print (`s_obj`), by id, with the
    /// percent it was at when each was first seen skipped.
    skipped: BTreeMap<i64, u8>,
    /// The AMS units and the air in them.
    pub ams: Vec<AmsUnit>,
    /// The spool weight each tray's `remain` percent is of, in grams.
    weights: BTreeMap<i16, u32>,
    /// A humidity reading that jumped, waiting for the next to agree.
    doubted: BTreeMap<i16, u8>,
    /// The printer's error code for the print, 0 for none.
    print_error: i64,
    /// The printer's health messages, as (attr, code).
    hms: Vec<(i64, i64)>,
    /// Temperatures and progress, merged from the reports.
    telemetry: Telemetry,
    /// The printer gave a percent for the current print.
    percent_known: bool,
    /// Where the current print paused or changed trays, to tell at its end
    /// whether a spool ran out.
    pub(super) watch: ran_out::Watch,
}

/// How much of each tray's spool was left, and what the spool weighs, when
/// a print started: kept so the percent used over the print can be turned
/// into grams when the print's file can't be read.
pub type Remains = BTreeMap<i16, Remain>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Remain {
    /// Percent of the spool left.
    pub pct: u8,
    /// The spool's filament when full, in grams.
    pub weight_g: u32,
}

/// The print error a printer reports when its print was cancelled by hand,
/// which isn't a fault.
const CANCELLED: i64 = 0x0300_400C;
/// Health messages that report routine progress, not a problem.
const HMS_STATUS: &[&str] = &[
    // Inspecting the first layer.
    "HMS_0C00_0300_0003_000B",
];
/// A humidity reading this far from the last is held back until the next
/// one agrees: the AMS now and then reports one wildly wrong sample.
const HUMIDITY_JUMP: u8 = 5;

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A finite number, from a JSON number or a string of one.
fn float(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|f| f.is_finite())
}

/// The heater with the reported temperature and target put over the last
/// ones. A report that has neither leaves it as it was.
fn heater(old: Option<&Heater>, current: Option<f64>, target: Option<f64>) -> Option<Heater> {
    use rust_decimal::prelude::ToPrimitive;
    let current = current.or_else(|| old.and_then(|h| h.current_c.to_f64()))?;
    let target = target.or_else(|| old.and_then(|h| h.target_c?.to_f64()));
    Some(Heater::new(current, target))
}

/// The printer's speed setting, as its own app words it.
fn speed(level: i64) -> Option<&'static str> {
    match level {
        1 => Some("Silent"),
        2 => Some("Standard"),
        3 => Some("Sport"),
        4 => Some("Ludicrous"),
        _ => None,
    }
}

fn is_active(state: &str) -> bool {
    matches!(state, "PREPARE" | "RUNNING" | "PAUSE" | "SLICING")
}

/// `FFFFFFFF` (RGBA) as `#FFFFFF`.
fn tray_color(v: &Value) -> Option<String> {
    let s = text(v)?;
    let hex = s.trim_start_matches('#');
    (hex.len() >= 6 && hex[..6].chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex[..6].to_ascii_uppercase()))
}

/// The AMS unit a slot is in and its place there, both from 0: slot
/// `unit * 4 + position` for the AMS units, and the unit's own number (128
/// and up) for an AMS HT, which holds one spool. None for an external spool.
pub fn unit_of(slot: i16) -> Option<(i16, i16)> {
    match slot {
        0..=127 => Some((slot / 4, slot % 4)),
        128..=253 => Some((slot, 0)),
        _ => None,
    }
}

/// The slot of a tray in an AMS unit, the other way round from [`unit_of`].
pub fn slot_of(unit: i16, position: i16) -> i16 {
    if unit >= 128 {
        unit
    } else {
        unit * 4 + position
    }
}

/// What a person calls an AMS unit: "AMS 2", "AMS HT 1".
pub fn unit_label(unit: i16) -> String {
    if unit >= 128 {
        format!("AMS HT {}", unit - 127)
    } else {
        format!("AMS {}", unit + 1)
    }
}

/// What a person calls the slot: "AMS 1 · slot 2", "AMS HT 1", "External spool".
pub fn slot_label(slot: i16) -> String {
    match (unit_of(slot), slot) {
        (Some((unit, _)), 128..) => unit_label(unit),
        (Some((unit, position)), _) => format!("{} · slot {}", unit_label(unit), position + 1),
        (None, 254) => "External spool".into(),
        (None, _) => format!("External spool {}", slot - 253),
    }
}

fn tray(slot: i16, t: &Value) -> Option<Tray> {
    let filament_type = t.get("tray_type").and_then(text);
    // An empty slot has no type.
    filament_type.as_ref()?;
    let (unit, position) = unit_of(slot).unzip();
    Some(Tray {
        slot,
        label: slot_label(slot),
        unit,
        position,
        // -1 when the AMS doesn't know.
        remain_pct: t
            .get("remain")
            .and_then(int)
            .filter(|r| (0..=100).contains(r))
            .map(|r| r as u8),
        filament_type,
        color_hex: t.get("tray_color").and_then(tray_color),
        name: t.get("tray_sub_brands").and_then(text),
        tag: tray_tag(t),
    })
}

/// The health message's code as Bambu Lab writes it, and what is known
/// about it: `attr` says which part, `code` how bad and what.
fn hms_fault(attr: i64, code: i64) -> Option<Fault> {
    let name = format!(
        "HMS_{:04X}_{:04X}_{:04X}_{:04X}",
        (attr >> 16) & 0xFFFF,
        attr & 0xFFFF,
        (code >> 16) & 0xFFFF,
        code & 0xFFFF
    );
    let severity = match (code >> 16) & 0xFFFF {
        1 => "fatal",
        2 => "serious",
        3 => "common",
        // Level 4 is information, and anything else isn't a level.
        _ => return None,
    };
    if HMS_STATUS.contains(&name.as_str()) {
        return None;
    }
    let part = match (attr >> 24) & 0xFF {
        0x03 => "motion controller",
        0x05 => "mainboard",
        0x07 => "AMS",
        0x08 => "toolhead",
        0x0C => "camera",
        _ => "printer",
    };
    Some(Fault {
        text: format!(
            "The printer reports a {severity} problem with its {part} ({name}). Its screen, \
             Bambu Studio or Bambu Handy says what to do."
        ),
        code: name,
    })
}

/// The print error's code as Bambu Lab writes it, like `0700_8006`.
fn print_fault(error: i64) -> Option<Fault> {
    if error <= 0 || error == CANCELLED {
        return None;
    }
    let code = format!("{:04X}_{:04X}", (error >> 16) & 0xFFFF, error & 0xFFFF);
    Some(Fault {
        text: format!(
            "The printer stopped with error {code}. Its screen, Bambu Studio or Bambu Handy \
             says what to do."
        ),
        code,
    })
}

/// The weight of filament on a full spool, which the tray's `remain`
/// percent is of: 1000 for most Bambu Lab spools.
fn tray_weight(t: &Value) -> Option<u32> {
    t.get("tray_weight")
        .and_then(int)
        .filter(|w| (1..=20_000).contains(w))
        .map(|w| w as u32)
}

fn decimal(v: &Value) -> Option<Decimal> {
    match v {
        Value::Number(n) => n.to_string().parse().ok(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A Bambu Lab spool's RFID: its tray UUID, which both tags on the spool
/// share, or else the tag's own serial. All zeros means no tag.
fn tray_tag(t: &Value) -> Option<String> {
    ["tray_uuid", "tag_uid"].iter().find_map(|k| {
        let s = t.get(*k).and_then(text)?.trim().to_ascii_uppercase();
        (s.len() >= 8
            && s.len() <= 64
            && s.chars().all(|c| c.is_ascii_hexdigit())
            && s.chars().any(|c| c != '0'))
        .then_some(s)
    })
}

impl Tracker {
    /// The job's key: its task id with its name, else its name and start.
    /// The name is part of it because a printer's partial reports don't
    /// always repeat the task id, so the next print can carry the last
    /// one's: two plates of one project would be one job, and the second
    /// "already logged".
    fn key(&self) -> Option<String> {
        if let Some(id) = self.task_id.as_deref().filter(|id| *id != "0") {
            return Some(format!("task:{id}:{}", self.name.as_deref().unwrap_or("")));
        }
        let name = self.name.as_deref()?;
        Some(format!(
            "{name}@{}",
            self.start_time.as_deref().unwrap_or("")
        ))
    }

    /// Takes the temperatures and progress from a report, keeping what the
    /// report doesn't say. Only the first nozzle is read: the packed form a
    /// printer with two uses isn't decoded here.
    fn telemetry(&mut self, p: &Value) {
        let get = |k: &str| p.get(k).and_then(float);
        let t = &mut self.telemetry;
        if (get("nozzle_temper").is_some() || get("nozzle_target_temper").is_some())
            && let Some(h) = heater(
                t.nozzles.first(),
                get("nozzle_temper"),
                get("nozzle_target_temper"),
            )
        {
            t.nozzles = vec![h];
        }
        if let Some(h) = heater(t.bed.as_ref(), get("bed_temper"), get("bed_target_temper")) {
            t.bed = Some(h);
        }
        if let Some(c) = get("chamber_temper") {
            t.chamber = Some(Heater::new(c, None));
        }
        if let Some(n) = p.get("layer_num").and_then(int) {
            t.layer = i32::try_from(n).ok();
        }
        if let Some(n) = p.get("total_layer_num").and_then(int) {
            t.layers = i32::try_from(n).ok();
        }
        if let Some(m) = p.get("mc_remaining_time").and_then(int) {
            t.remaining_s = Some(m.max(0) * 60);
        }
        if let Some(l) = p.get("spd_lvl").and_then(int) {
            t.speed = speed(l).map(str::to_string);
        }
    }

    fn merge(&mut self, p: &Value) {
        if let Some(s) = p.get("gcode_state").and_then(text) {
            self.state = Some(s.to_ascii_uppercase());
        }
        if let Some(n) = p.get("mc_percent").and_then(int) {
            self.percent = n.clamp(0, 100) as u8;
            self.percent_known = true;
        }
        if let Some(s) = p.get("subtask_name").and_then(text) {
            self.name = Some(s);
        }
        if let Some(s) = p.get("gcode_file").and_then(text) {
            self.gcode_file = Some(s);
        }
        if let Some(s) = p.get("gcode_start_time").and_then(text) {
            self.start_time = Some(s);
        }
        if let Some(s) = p.get("task_id").and_then(text) {
            self.task_id = Some(s);
        }
        if let Some(m) = p.get("mapping").and_then(Value::as_array) {
            self.mapping = m.iter().filter_map(int).map(|v| v as i16).collect();
        }
        if let Some(e) = p.get("print_error").and_then(int) {
            self.print_error = e;
        }
        self.skips(p);
        self.telemetry(p);
        if let Some(list) = p.get("hms").and_then(Value::as_array) {
            self.hms = list
                .iter()
                .filter_map(|h| Some((h.get("attr").and_then(int)?, h.get("code").and_then(int)?)))
                .collect();
        }
        if let Some(ams) = p.get("ams") {
            if let Some(units) = ams.get("ams").and_then(Value::as_array) {
                let mut trays: Vec<Tray> = self
                    .trays
                    .iter()
                    .filter(|t| t.slot >= 254)
                    .cloned()
                    .collect();
                self.weights.retain(|slot, _| *slot >= 254);
                for unit in units {
                    let Some(id) = unit.get("id").and_then(int) else {
                        continue;
                    };
                    if (0..254).contains(&id) {
                        self.air(
                            id as i16,
                            unit.get("humidity_raw").and_then(int),
                            unit.get("humidity").and_then(int),
                            unit.get("temp").and_then(decimal),
                        );
                    }
                    for t in unit
                        .get("tray")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let Some(tid) = t.get("id").and_then(int) else {
                            continue;
                        };
                        let slot = if id >= 128 { id } else { id * 4 + tid };
                        if let Some(tr) = tray(slot as i16, t) {
                            if let Some(w) = tray_weight(t) {
                                self.weights.insert(tr.slot, w);
                            }
                            trays.push(tr);
                        }
                    }
                }
                self.trays = trays;
                // A unit that's gone takes its air with it.
                let ids: Vec<i64> = units
                    .iter()
                    .filter_map(|u| u.get("id").and_then(int))
                    .collect();
                self.ams.retain(|a| ids.contains(&i64::from(a.unit)));
            }
            if let Some(now) = ams.get("tray_now").and_then(int) {
                self.tray_now = Some(now as i16);
            }
        }
        // The external spool: `vt_tray` on most printers, `vir_slot` on the H2D.
        let mut external: Vec<&Value> = p.get("vt_tray").into_iter().collect();
        if let Some(v) = p.get("vir_slot").and_then(Value::as_array) {
            external.extend(v);
        }
        if !external.is_empty() {
            self.trays.retain(|t| t.slot < 254);
            self.weights.retain(|slot, _| *slot < 254);
            for (i, t) in external.into_iter().enumerate() {
                let slot = t.get("id").and_then(int).unwrap_or(254 + i as i64) as i16;
                if let Some(tr) = tray(slot, t) {
                    if let Some(w) = tray_weight(t) {
                        self.weights.insert(tr.slot, w);
                    }
                    self.trays.push(tr);
                }
            }
        }
        self.trays.sort_by_key(|t| t.slot);
    }

    /// Notes the objects the printer says are skipped (`s_obj`, a list of
    /// their ids), each with the percent the print was at when it was first
    /// seen there.
    fn skips(&mut self, p: &Value) {
        if let Some(list) = p.get("s_obj").and_then(Value::as_array) {
            for id in list.iter().filter_map(int) {
                self.skipped.entry(id).or_insert(self.percent);
            }
        }
    }

    /// Takes in what an AMS unit says about its air. Fields it leaves out
    /// keep their last value.
    fn air(&mut self, unit: i16, pct: Option<i64>, index: Option<i64>, temp: Option<Decimal>) {
        let at = match self.ams.iter().position(|a| a.unit == unit) {
            Some(i) => i,
            None => {
                self.ams.push(AmsUnit {
                    unit,
                    label: unit_label(unit),
                    humidity_pct: None,
                    humidity_level: None,
                    temperature_c: None,
                });
                self.ams.sort_by_key(|a| a.unit);
                self.ams.iter().position(|a| a.unit == unit).unwrap_or(0)
            }
        };
        let a = &mut self.ams[at];
        if let Some(pct) = pct.filter(|p| (1..=100).contains(p)).map(|p| p as u8) {
            let jumped = a
                .humidity_pct
                .is_some_and(|last| last.abs_diff(pct) > HUMIDITY_JUMP);
            let confirmed = self
                .doubted
                .get(&unit)
                .is_some_and(|d| d.abs_diff(pct) <= HUMIDITY_JUMP);
            if jumped && !confirmed {
                self.doubted.insert(unit, pct);
            } else {
                self.doubted.remove(&unit);
                a.humidity_pct = Some(pct);
            }
        }
        // The printer counts 5 as dry and 1 as wet; Bambu Studio and Bambu
        // Handy show it the other way round, which is what people know.
        if let Some(i) = index.filter(|i| (1..=5).contains(i)) {
            a.humidity_level = Some(6 - i as u8);
        }
        if let Some(t) = temp.filter(|t| *t > Decimal::from(-40) && *t < Decimal::from(150)) {
            a.temperature_c = Some(t.round_dp(1));
        }
    }

    /// Takes in the line some printers send instead, on `mc_print`:
    /// `[AMS][TASK]ams0 temp:18.4;humidity:30%;humidity_idx:4`.
    fn air_line(&mut self, line: &str) {
        let Some(rest) = line.trim().strip_prefix("[AMS][TASK]ams") else {
            return;
        };
        let Some((unit, fields)) = rest.split_once(' ') else {
            return;
        };
        let Ok(unit) = unit.parse::<i16>() else {
            return;
        };
        if !(0..254).contains(&unit) {
            return;
        }
        let field = |name: &str| {
            fields.split(';').find_map(|f| {
                let (k, v) = f.split_once(':')?;
                (k.trim() == name).then(|| v.trim().trim_end_matches('%').to_string())
            })
        };
        // Only a line about the air: other task lines name the unit too.
        if field("humidity").is_none() && field("temp").is_none() {
            return;
        }
        self.air(
            unit,
            field("humidity").and_then(|v| v.parse().ok()),
            field("humidity_idx").and_then(|v| v.parse().ok()),
            field("temp").and_then(|v| v.parse().ok()),
        );
    }

    /// What's left on each tray's spool now, for the trays that say.
    pub fn remains(&self) -> Remains {
        self.trays
            .iter()
            .filter_map(|t| {
                Some((
                    t.slot,
                    Remain {
                        pct: t.remain_pct?,
                        weight_g: *self.weights.get(&t.slot)?,
                    },
                ))
            })
            .collect()
    }

    /// The grams each tray gave since `start`, from the percent its spool
    /// lost. The AMS counts in whole percents, so this is to the nearest
    /// 10 g on a 1 kg spool: an estimate for a person to check, no more.
    /// A tray whose spool was changed meanwhile (more left than before, or
    /// another weight) has none.
    pub fn used_since(&self, start: &Remains) -> BTreeMap<i16, Decimal> {
        let now = self.remains();
        start
            .iter()
            .filter_map(|(slot, was)| {
                let is = now.get(slot)?;
                if is.weight_g != was.weight_g || is.pct >= was.pct {
                    return None;
                }
                let grams = Decimal::from(was.pct - is.pct) * Decimal::from(was.weight_g)
                    / Decimal::ONE_HUNDRED;
                Some((*slot, grams.round_dp(0)))
            })
            .collect()
    }

    /// What the printer says is wrong with it now.
    pub fn faults(&self) -> Vec<Fault> {
        let mut out: Vec<Fault> = print_fault(self.print_error).into_iter().collect();
        for (attr, code) in &self.hms {
            if let Some(f) = hms_fault(*attr, *code)
                && !out.contains(&f)
            {
                out.push(f);
            }
        }
        out
    }

    /// Takes in one report (the JSON sent on the report topic) and says
    /// whether a print started or ended.
    pub fn report(&mut self, msg: &Value) -> Vec<JobEvent> {
        if let Some(line) = msg
            .get("mc_print")
            .and_then(|m| m.get("param"))
            .and_then(Value::as_str)
        {
            self.air_line(line);
        }
        let Some(p) = msg.get("print") else {
            return Vec::new();
        };
        let was_active = self.state.as_deref().is_some_and(is_active);
        self.merge(p);
        let mut out = Vec::new();
        let Some(state) = self.state.clone() else {
            return out;
        };
        let key = self.key();
        let end_checked = self.end_checked;
        if matches!(state.as_str(), "FINISH" | "FAILED") && key.is_some() {
            self.end_checked = true;
        }
        if is_active(&state) {
            if let Some(key) = key
                && (!was_active || self.current.as_ref() != Some(&key))
            {
                self.current = Some(key.clone());
                // The same job printed again ends again.
                self.ended = None;
                self.trays_used.clear();
                self.best_percent = 0;
                // The last print's 100% isn't this one's.
                if p.get("mc_percent").is_none() {
                    self.percent = 0;
                }
                self.percent_known = p.get("mc_percent").and_then(int).is_some();
                self.watch.start();
                // Nor are its skipped objects. A print found already running
                // (after a restart) keeps what it skipped; one just starting
                // has skipped nothing, whatever list is left from the last.
                self.skipped.clear();
                if state == "RUNNING" {
                    self.skips(p);
                }
                out.push(JobEvent::Started {
                    key,
                    name: self.name.clone().unwrap_or_default(),
                    gcode_file: self.gcode_file.clone(),
                });
            }
            if state == "RUNNING"
                && let Some(now) = self.tray_now.filter(|t| *t != NO_TRAY && *t >= 0)
            {
                self.trays_used.insert(now);
            }
            self.best_percent = self.best_percent.max(self.percent);
            self.watch.seen(ran_out::Seen {
                state,
                percent: self.percent_known.then_some(self.percent),
                tray: self.feeding(),
                error: p.get("print_error").and_then(int),
                start: self.start_time.clone(),
            });
        } else if matches!(state.as_str(), "FINISH" | "FAILED")
            && let Some(key) = key
            && (was_active || !end_checked)
            && self.ended.as_ref() != Some(&key)
        {
            self.ended = Some(key.clone());
            self.current = None;
            let finished = state == "FINISH";
            out.push(JobEvent::Ended {
                key,
                name: self.name.clone().unwrap_or_default(),
                gcode_file: self.gcode_file.clone(),
                finished,
                percent: if finished {
                    100
                } else {
                    self.best_percent.max(self.percent)
                },
                skipped: self.skipped.values().copied().collect(),
            });
        }
        out
    }

    /// The tray the printer feeds from. Without an AMS that can only be the
    /// external spool, whether or not the printer says so.
    fn feeding(&self) -> Option<i16> {
        self.tray_now
            .filter(|t| *t != NO_TRAY && *t >= 0)
            .or(match self.trays.as_slice() {
                [only] if self.ams.is_empty() && only.slot >= 254 => Some(only.slot),
                _ => None,
            })
    }

    /// The print being followed.
    pub(super) fn job(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Goes on with what was noted about the job before Rollcall restarted.
    pub(super) fn restore_notes(&mut self, notes: ran_out::Notes) {
        self.watch.restore(notes, self.start_time.as_deref());
    }

    /// The printer's slot that fed `slot` (the print's filament number,
    /// from 1), when it can be told.
    pub fn tray_for(&self, print: &SlicedPrint, slot: i16) -> Option<i16> {
        if let Some(&t) = self.mapping.get(slot as usize - 1)
            && t >= 0
            && t != NO_TRAY
        {
            return Some(t);
        }
        if print.slots.len() == 1 && self.trays_used.len() == 1 {
            return self.trays_used.first().copied();
        }
        let usage = print.slots.iter().find(|s| s.slot == slot)?;
        let ty = usage.filament_type.as_deref()?.to_ascii_uppercase();
        let color = usage.color_hex.as_deref()?.to_ascii_uppercase();
        let mut same = self.trays.iter().filter(|t| {
            t.filament_type
                .as_deref()
                .map(str::to_ascii_uppercase)
                .as_deref()
                == Some(&ty)
                && t.color_hex.as_deref() == Some(&color)
        });
        match (same.next(), same.next()) {
            (Some(t), None) => Some(t.slot),
            _ => None,
        }
    }

    pub fn live(&self, live: &mut Live) {
        self.live_at(live, chrono::Utc::now().timestamp());
    }

    /// Forgets the temperatures and progress, for a new connection. The
    /// rest is kept across reconnects, with a note that reports were missed.
    pub fn forget_telemetry(&mut self) {
        self.telemetry = Telemetry::default();
        self.watch.reconnected();
    }

    /// `live`, with the time it is now in epoch seconds.
    fn live_at(&self, live: &mut Live, now: i64) {
        let active = self.state.as_deref().is_some_and(is_active);
        live.telemetry = self.telemetry.clone();
        if active {
            live.telemetry.elapsed_s = self
                .start_time
                .as_deref()
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|s| *s > 0)
                .map(|s| (now - s).max(0));
            live.telemetry.active_slot = self.tray_now.filter(|t| *t != NO_TRAY && *t >= 0);
        } else {
            live.telemetry.clear_job();
        }
        // Bambu Lab reports a print you cancelled as FAILED, with the cancel
        // error: the person sees it as cancelled. Print logging reads the
        // tracker's own state, so it's unchanged.
        live.print_state = match self.state.as_deref() {
            Some("FAILED") if self.print_error == CANCELLED => Some("CANCELLED".into()),
            _ => self.state.clone(),
        };
        live.busy = active;
        live.paused = active && self.state.as_deref() == Some("PAUSE");
        live.job = self.name.clone();
        live.progress = self
            .state
            .as_deref()
            .is_some_and(is_active)
            .then_some(self.percent);
        live.trays = self.trays.clone();
        live.ams = self.ams.clone();
        live.faults = self.faults();
    }
}

/// Where the printer keeps the file it's printing: the path it reports when
/// that's a 3MF, then by name in the SD card's root, `cache/` (where slicers
/// send prints) or `model/`.
pub fn file_candidates(name: &str, gcode_file: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(f) = gcode_file
        .map(str::trim)
        .filter(|f| f.to_ascii_lowercase().ends_with(".3mf"))
    {
        let mut path = f;
        for prefix in ["ftp://", "file://", "/mnt/sdcard", "/sdcard"] {
            path = path.strip_prefix(prefix).unwrap_or(path);
        }
        let path = format!("/{}", path.trim_start_matches('/'));
        let file = path.rsplit('/').next().unwrap_or_default().to_string();
        out.push(path);
        out.push(format!("/cache/{file}"));
    }
    if !name.is_empty() {
        for dir in ["/cache/", "/", "/model/"] {
            for ext in [".gcode.3mf", ".3mf"] {
                out.push(format!("{dir}{name}{ext}"));
            }
        }
    }
    out.dedup();
    out
}

/// Letters and digits only, lower case, for comparing file and job names.
fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Words, lower case, for comparing file and job names.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The file in `files` most like the job's name: one whose name starts the
/// job's (MakerWorld and Bambu Handy add the plate's name to the job) or
/// the other way round (the slicer may add the filament and time). A short
/// name like "Max" must match whole words: "Max_PLA_1h2m.3mf", not
/// "Maximus.3mf". None when nothing is close.
pub fn closest_file<'a>(name: &str, files: &'a [String]) -> Option<&'a String> {
    let job = plain(name);
    let job_words = words(name);
    if job.is_empty() {
        return None;
    }
    files
        .iter()
        .filter_map(|f| {
            let lower = f.to_ascii_lowercase();
            let raw = lower
                .strip_suffix(".gcode.3mf")
                .or_else(|| lower.strip_suffix(".3mf"))?;
            let stem = plain(raw);
            let stem_words = words(raw);
            let close = stem == job
                || (job.len() >= 4
                    && stem.len() >= 4
                    && (job.starts_with(&stem) || stem.starts_with(&job)))
                || stem_words.starts_with(&job_words)
                || (!stem_words.is_empty() && job_words.starts_with(&stem_words));
            close.then_some((stem.len(), f))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, f)| f)
}

/// How many folders in the printer's root are searched for print files.
const MAX_FOLDERS: usize = 12;

/// Whether a name in the printer's root may be a folder: no extension, and
/// not one of the folders that never hold prints.
fn maybe_folder(name: &str) -> bool {
    !name.contains('.')
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "cache" | "timelapse" | "ipcam" | "logger" | "log" | "logs" | "verify_job"
        )
}

/// The connection details Rollcall needs.
#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub serial: String,
    pub access_code: String,
    pub mqtt_port: u16,
    pub ftps_port: u16,
    /// How the connections are opened: from Rollcall, as far as the
    /// printer's owner may connect, or through a connector. Both the MQTT and
    /// the FTPS connections go this way and check where they go (see
    /// `Dial::tcp`).
    pub dial: Dial,
}

/// How many print files are downloaded and read at once, over every
/// printer: a file is held in memory until it's read, so this and the
/// largest file fetched bound what the downloads can take together.
static FETCHES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
/// How long a download waits for its turn.
const FETCH_WAIT: Duration = Duration::from_secs(120);
/// How long one download and its reading may take in all.
const FETCH_TIME: Duration = Duration::from_secs(15 * 60);

/// Downloads and reads the print's 3MF, saying in the log which file it read
/// and why it couldn't use it.
pub async fn fetch_print(
    config: Arc<rustls::ClientConfig>,
    t: &Target,
    name: &str,
    gcode_file: Option<&str>,
) -> std::io::Result<Option<SlicedPrint>> {
    let _turn = match tokio::time::timeout(FETCH_WAIT, FETCHES.acquire()).await {
        Ok(Ok(turn)) => turn,
        _ => {
            return Err(std::io::Error::other(
                "other printers' files are still being read",
            ));
        }
    };
    match tokio::time::timeout(FETCH_TIME, fetch_print_now(config, t, name, gcode_file)).await {
        Ok(done) => done,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "the print file took too long to download",
        )),
    }
}

async fn fetch_print_now(
    config: Arc<rustls::ClientConfig>,
    t: &Target,
    name: &str,
    gcode_file: Option<&str>,
) -> std::io::Result<Option<SlicedPrint>> {
    let plate = gcode_file.and_then(threemf::plate_from);
    let mut ftp = Ftps::login(config, &t.host, t.ftps_port, USER, &t.access_code, &t.dial).await?;
    let mut found = None;
    for path in file_candidates(name, gcode_file) {
        if let Some(bytes) = ftp.get(&path).await? {
            found = Some((path, bytes));
            break;
        }
    }
    // Not under the job's name: the closest name in `cache/`, the root, or a
    // folder in the root (printers with internal storage keep prints in
    // their own folders), else the newest print file in any of them.
    if found.is_none() {
        let mut dirs: Vec<String> = vec!["/cache/".into(), "/".into()];
        let mut newest: Option<(String, String)> = None;
        let mut checked = 0;
        let mut seen = Vec::new();
        let mut i = 0;
        while i < dirs.len() && found.is_none() {
            let dir = dirs[i].clone();
            i += 1;
            let entries = ftp.list(&dir).await?;
            seen.push(match (entries.is_empty(), ftp.last_refusal()) {
                (true, Some(why)) => format!("{dir}: {why}"),
                _ => format!(
                    "{dir}: {}",
                    entries
                        .iter()
                        .take(12)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
            if dir == "/" {
                for d in entries.iter().filter(|e| maybe_folder(e)).take(MAX_FOLDERS) {
                    let d = format!("/{d}/");
                    if !dirs.contains(&d) {
                        dirs.push(d);
                    }
                }
            }
            let files: Vec<String> = entries
                .into_iter()
                .filter(|f| f.to_ascii_lowercase().ends_with(".3mf"))
                .collect();
            if let Some(f) = closest_file(name, &files) {
                let path = format!("{dir}{f}");
                if let Some(bytes) = ftp.get(&path).await? {
                    found = Some((path, bytes));
                    break;
                }
            }
            for f in &files {
                if checked >= 200 {
                    break;
                }
                checked += 1;
                let path = format!("{dir}{f}");
                if let Some(at) = ftp.modified(&path).await?
                    && newest.as_ref().is_none_or(|(t, _)| at > *t)
                {
                    newest = Some((at, path));
                }
            }
        }
        if found.is_none()
            && let Some((_, path)) = newest
        {
            tracing::info!(
                "printer {}: no file named like {name:?} (reported file {gcode_file:?}); \
                 trying the newest, {path}",
                t.host
            );
            found = ftp.get(&path).await?.map(|b| (path, b));
        }
        if found.is_none() {
            tracing::info!(
                "printer {}: no print file for {name:?} (reported file {gcode_file:?}); \
                 what the printer's storage holds: {}",
                t.host,
                seen.join("; ")
            );
        }
    }
    ftp.quit().await;
    let Some((path, bytes)) = found else {
        return Ok(None);
    };
    // Unpacking is work for a thread of its own, not one that serves requests.
    let size = bytes.len();
    let (sliced, holds) = tokio::task::spawn_blocking(move || {
        let sliced = threemf::parse(&bytes, plate);
        let holds = sliced.is_none().then(|| threemf::describe(&bytes));
        (sliced, holds)
    })
    .await
    .map_err(std::io::Error::other)?;
    match &sliced {
        Some(p) => tracing::info!(
            "printer {}: read {name:?} from {path}: {} filament(s)",
            t.host,
            p.slots.len()
        ),
        None => tracing::info!(
            "printer {}: {path} ({size} bytes) has no filament amounts for {name:?} \
             (plate {plate:?}, reported file {gcode_file:?}); {}",
            t.host,
            holds.unwrap_or_default()
        ),
    }
    Ok(sliced)
}

/// A connection to the printer's MQTT broker.
pub struct Session {
    client: mqtt::Client<tokio_rustls::client::TlsStream<BoxIo>>,
    ping: tokio::time::Interval,
    quiet: u8,
}

impl Session {
    /// Connects, subscribes to the printer's reports and asks for its full state.
    pub async fn open(config: Arc<rustls::ClientConfig>, t: &Target) -> std::io::Result<Self> {
        let stream = tokio::time::timeout(
            Duration::from_secs(15),
            tls::connect(&config, &t.host, t.mqtt_port, &t.dial),
        )
        .await
        .map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::TimedOut, "the printer didn't answer")
        })??;
        let client_id = format!("rollcall-{}", &crate::auth::new_secret()[..8]);
        let mut client =
            mqtt::Client::connect(stream, &client_id, USER, &t.access_code, 30).await?;
        client
            .subscribe(&format!("device/{}/report", t.serial))
            .await?;
        // Ask for the full state once; after that, reports come by themselves.
        client
            .publish(
                &format!("device/{}/request", t.serial),
                br#"{"pushing":{"sequence_id":"0","command":"pushall"}}"#,
            )
            .await?;
        let mut ping = tokio::time::interval(Duration::from_secs(20));
        ping.tick().await;
        Ok(Self {
            client,
            ping,
            quiet: 0,
        })
    }

    /// The next report, keeping the connection alive meanwhile.
    pub async fn next(&mut self) -> std::io::Result<Value> {
        loop {
            tokio::select! {
                pkt = self.client.next() => {
                    self.quiet = 0;
                    if let mqtt::Packet::Publish { payload, .. } = pkt?
                        && let Ok(v) = serde_json::from_slice::<Value>(&payload)
                    {
                        return Ok(v);
                    }
                }
                _ = self.ping.tick() => {
                    self.quiet += 1;
                    if self.quiet > 3 {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "the printer stopped answering",
                        ));
                    }
                    self.client.ping().await?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::SlotUsage;
    use rust_decimal::Decimal;
    use serde_json::json;

    fn usage(slot: i16, ty: &str, color: &str) -> SlotUsage {
        SlotUsage {
            slot,
            grams: Decimal::ONE,
            profile: None,
            filament_type: Some(ty.into()),
            color_hex: Some(color.into()),
        }
    }

    const FULL: &str = r#"{"print":{"gcode_state":"RUNNING","nozzle_temper":219.9,"nozzle_target_temper":220,"bed_temper":55.1,"bed_target_temper":55,"chamber_temper":35,"layer_num":63,"total_layer_num":136,"mc_remaining_time":56,"spd_lvl":2,"subtask_name":"ring","ams":{"tray_now":"5"}}}"#;

    fn heat(c: f64, t: Option<f64>) -> Heater {
        Heater::new(c, t)
    }

    fn live_of(t: &Tracker) -> Live {
        let mut live = Live::default();
        t.live_at(&mut live, 1_764_500_100);
        live
    }

    /// A cancelled print reads CANCELLED, a failed one FAILED.
    #[test]
    fn a_cancelled_print_is_not_called_failed() {
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "RUNNING", "subtask_name": "ring", "print_error": 0}}),
        );
        t.report(&json!({"print": {"gcode_state": "FAILED", "print_error": 50348044}}));
        assert_eq!(live_of(&t).print_state.as_deref(), Some("CANCELLED"));
        assert_eq!(t.state.as_deref(), Some("FAILED"));

        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "RUNNING", "subtask_name": "ring", "print_error": 0}}),
        );
        t.report(&json!({"print": {"gcode_state": "FAILED", "print_error": 117473286}}));
        assert_eq!(live_of(&t).print_state.as_deref(), Some("FAILED"));
    }

    /// A running or paused print is under way; a finished one isn't.
    #[test]
    fn busy_and_paused_from_the_gcode_state() {
        let live_in = |state: &str| {
            let mut t = Tracker::default();
            t.report(&json!({"print": {"gcode_state": state, "subtask_name": "ring"}}));
            let l = live_of(&t);
            (l.busy, l.paused)
        };
        assert_eq!(live_in("RUNNING"), (true, false));
        assert_eq!(live_in("PREPARE"), (true, false));
        assert_eq!(live_in("PAUSE"), (true, true));
        assert_eq!(live_in("FINISH"), (false, false));
        assert_eq!(live_in("FAILED"), (false, false));
        assert_eq!(live_in("IDLE"), (false, false));
    }

    #[test]
    fn telemetry_from_a_full_report() {
        let mut t = Tracker::default();
        t.report(&serde_json::from_str(FULL).unwrap());
        let tel = live_of(&t).telemetry;
        assert_eq!(tel.nozzles, vec![heat(219.9, Some(220.0))]);
        assert_eq!(tel.bed, Some(heat(55.1, Some(55.0))));
        assert_eq!(tel.chamber, Some(heat(35.0, None)));
        assert_eq!(tel.layer, Some(63));
        assert_eq!(tel.layers, Some(136));
        assert_eq!(tel.remaining_s, Some(3360));
        assert_eq!(tel.speed.as_deref(), Some("Standard"));
        assert_eq!(tel.active_slot, Some(5));
    }

    #[test]
    fn elapsed_comes_from_the_start_time() {
        let mut t = Tracker::default();
        t.report(&serde_json::from_str(FULL).unwrap());
        assert_eq!(live_of(&t).telemetry.elapsed_s, None);
        t.report(&json!({"print": {"gcode_start_time": "1764500000"}}));
        assert_eq!(live_of(&t).telemetry.elapsed_s, Some(100));
        t.report(&json!({"print": {"gcode_start_time": "0"}}));
        assert_eq!(live_of(&t).telemetry.elapsed_s, None);
    }

    #[test]
    fn partial_report_keeps_temperatures() {
        let mut t = Tracker::default();
        t.report(&serde_json::from_str(FULL).unwrap());
        t.report(&json!({"print": {"mc_percent": 51}}));
        let tel = live_of(&t).telemetry;
        assert_eq!(tel.bed, Some(heat(55.1, Some(55.0))));
        assert_eq!(tel.layer, Some(63));
        // A new temperature keeps the old target.
        t.report(&json!({"print": {"bed_temper": 56.0}}));
        assert_eq!(live_of(&t).telemetry.bed, Some(heat(56.0, Some(55.0))));
    }

    #[test]
    fn finished_print_clears_job_fields() {
        let mut t = Tracker::default();
        t.report(&serde_json::from_str(FULL).unwrap());
        t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        let tel = live_of(&t).telemetry;
        assert_eq!(tel.layer, None);
        assert_eq!(tel.remaining_s, None);
        assert_eq!(tel.active_slot, None);
        assert!(!tel.nozzles.is_empty());
    }

    #[test]
    fn a_new_connection_forgets_the_telemetry() {
        let mut t = Tracker::default();
        t.report(&serde_json::from_str(FULL).unwrap());
        t.forget_telemetry();
        t.report(&json!({"print": {"mc_percent": 51}}));
        let tel = live_of(&t).telemetry;
        assert_eq!(tel.bed, None);
        assert!(tel.nozzles.is_empty());
        assert_eq!(tel.layer, None);
    }

    #[test]
    fn remaining_time_is_not_negative() {
        let mut t = Tracker::default();
        t.report(&json!({"print": {"gcode_state": "RUNNING", "mc_remaining_time": 0}}));
        assert_eq!(live_of(&t).telemetry.remaining_s, Some(0));
        t.report(&json!({"print": {"mc_remaining_time": -5}}));
        assert_eq!(live_of(&t).telemetry.remaining_s, Some(0));
    }

    #[test]
    fn unknown_speed_level_is_none() {
        let mut t = Tracker::default();
        t.report(&json!({"print": {"gcode_state": "RUNNING", "spd_lvl": 9}}));
        assert_eq!(live_of(&t).telemetry.speed, None);
    }

    #[test]
    fn temperatures_that_are_not_numbers_are_skipped() {
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"bed_temper": "NaN", "nozzle_temper": "inf", "chamber_temper": "x"}}),
        );
        let tel = live_of(&t).telemetry;
        assert_eq!(tel.bed, None);
        assert!(tel.nozzles.is_empty());
        assert_eq!(tel.chamber, None);
    }

    #[test]
    fn follows_a_print() {
        let mut t = Tracker::default();
        let full = json!({"print": {
            "command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
            "ams": {"ams": [{"id": "0", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FFFFFFFF", "tray_sub_brands": "PLA Basic"},
                {"id": "1"},
                {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}
            ]}, {"id": "128", "tray": [{"id": "0", "tray_type": "PLA", "tray_color": "000000FF"}]}],
            "tray_now": "255"},
            "vt_tray": {"id": "254", "tray_type": "TPU", "tray_color": "00FF00FF"}
        }});
        assert!(t.report(&full).is_empty());
        let slots: Vec<_> = t.trays.iter().map(|t| (t.slot, t.label.clone())).collect();
        assert_eq!(
            slots,
            vec![
                (0, "AMS 1 · slot 1".into()),
                (2, "AMS 1 · slot 3".into()),
                (128, "AMS HT 1".into()),
                (254, "External spool".into())
            ]
        );
        assert_eq!(t.trays[0].color_hex.as_deref(), Some("#FFFFFF"));

        let start = json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Benchy",
            "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764500000", "task_id": "0"}});
        assert_eq!(
            t.report(&start),
            vec![JobEvent::Started {
                key: "Benchy@1764500000".into(),
                name: "Benchy".into(),
                gcode_file: Some("/data/Metadata/plate_1.gcode".into())
            }]
        );
        // Partial reports while it runs.
        assert!(t.report(&json!({"print": {"gcode_state": "RUNNING", "mc_percent": 10, "ams": {"tray_now": "2"}}})).is_empty());
        assert!(t.report(&json!({"print": {"mc_percent": 55}})).is_empty());
        assert_eq!(t.trays_used.iter().copied().collect::<Vec<_>>(), vec![2]);

        // Cancelled at 55%.
        let end = t.report(&json!({"print": {"gcode_state": "FAILED", "mc_percent": 0}}));
        assert_eq!(
            end,
            vec![JobEvent::Ended {
                key: "Benchy@1764500000".into(),
                name: "Benchy".into(),
                gcode_file: Some("/data/Metadata/plate_1.gcode".into()),
                finished: false,
                percent: 55,
                skipped: Vec::new(),
            }]
        );
        // Repeated reports of the same end say nothing more.
        assert!(
            t.report(&json!({"print": {"gcode_state": "FAILED"}}))
                .is_empty()
        );

        let print = SlicedPrint {
            slots: vec![usage(1, "PETG", "#FF0000")],
            ..Default::default()
        };
        assert_eq!(t.tray_for(&print, 1), Some(2));
    }

    /// The AMS part of a report, as in the public notes on the format
    /// (OpenBambuAPI's `mqtt.md`): two units, the second read by its
    /// newer firmware in percent as well.
    fn ams_report(remain_a: i64, remain_b: i64, humidity_raw: &str) -> Value {
        json!({"print": {"ams": {
            "ams": [
                {"id": "0", "humidity": "4", "temp": "22.7", "tray": [
                    {"id": "0", "remain": remain_a, "tray_type": "PLA", "tray_color": "FFFFFFFF",
                     "tray_weight": "1000", "tray_uuid": "A1B2C3D4E5F60718293A4B5C6D7E8F90"},
                    {"id": "1", "remain": -1, "tray_type": "PETG", "tray_color": "000000FF",
                     "tray_weight": "0"},
                    {"id": "2"}
                ]},
                {"id": "1", "humidity": "2", "humidity_raw": humidity_raw, "temp": "25.4", "tray": [
                    {"id": "1", "remain": remain_b, "tray_type": "PETG", "tray_color": "FF0000FF",
                     "tray_weight": "250"}
                ]}
            ],
            "ams_exist_bits": "3", "tray_exist_bits": "23", "tray_now": "255"
        }}})
    }

    #[test]
    fn reads_what_the_ams_holds_and_its_air() {
        let mut t = Tracker::default();
        t.report(&ams_report(85, 40, "38"));
        let seen: Vec<_> = t
            .trays
            .iter()
            .map(|t| (t.slot, t.unit, t.position, t.remain_pct, t.label.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                (0, Some(0), Some(0), Some(85), "AMS 1 · slot 1"),
                // The AMS doesn't know how much is on a spool with no tag.
                (1, Some(0), Some(1), None, "AMS 1 · slot 2"),
                (5, Some(1), Some(1), Some(40), "AMS 2 · slot 2"),
            ]
        );
        // The printer counts 5 as dry; people know it as 1.
        assert_eq!(t.ams.len(), 2);
        assert_eq!(
            (
                t.ams[0].label.as_str(),
                t.ams[0].humidity_level,
                t.ams[0].humidity_pct
            ),
            ("AMS 1", Some(2), None)
        );
        assert_eq!(
            (
                t.ams[1].label.as_str(),
                t.ams[1].humidity_level,
                t.ams[1].humidity_pct
            ),
            ("AMS 2", Some(4), Some(38))
        );
        assert_eq!(t.ams[1].temperature_c, Some(Decimal::new(254, 1)));

        // One wild sample is held back; the next agreeing with it is taken.
        t.report(&ams_report(85, 40, "88"));
        assert_eq!(t.ams[1].humidity_pct, Some(38));
        t.report(&ams_report(85, 40, "39"));
        assert_eq!(t.ams[1].humidity_pct, Some(39));
        t.report(&ams_report(85, 40, "60"));
        t.report(&ams_report(85, 40, "61"));
        assert_eq!(t.ams[1].humidity_pct, Some(61));

        // Printers that only send the percent as a line of text.
        t.report(
            &json!({"mc_print": {"command": "push_info", "sequence_id": "83",
            "param": "[AMS][TASK]ams0 temp:18.4;humidity:30%;humidity_idx:4"}}),
        );
        assert_eq!(t.ams[0].humidity_pct, Some(30));
        assert_eq!(t.ams[0].temperature_c, Some(Decimal::new(184, 1)));
        t.report(&json!({"mc_print": {"param": "[AMS][TASK]ams0 tray 1 loaded"}}));
        assert_eq!(t.ams[0].humidity_pct, Some(30));

        // A unit that's unplugged goes, with its trays.
        t.report(&json!({"print": {"ams": {"ams": [{"id": "0", "tray": []}]}}}));
        assert_eq!(t.ams.len(), 1);
        assert!(t.trays.is_empty());
    }

    #[test]
    fn the_percent_a_spool_lost_estimates_the_grams() {
        let mut t = Tracker::default();
        t.report(&ams_report(85, 40, "38"));
        let start = t.remains();
        assert_eq!(
            start.get(&0),
            Some(&Remain {
                pct: 85,
                weight_g: 1000
            })
        );
        // A spool with no tag has nothing to compare.
        assert!(!start.contains_key(&1));
        assert!(t.used_since(&start).is_empty());
        // 3% of a 1 kg spool and 8% of a 250 g one.
        t.report(&ams_report(82, 32, "38"));
        let used = t.used_since(&start);
        assert_eq!(used.get(&0), Some(&Decimal::from(30)));
        assert_eq!(used.get(&5), Some(&Decimal::from(20)));
        // A spool swapped for a fuller one says nothing about the print.
        t.report(&ams_report(100, 32, "38"));
        assert!(!t.used_since(&start).contains_key(&0));
        // It survives being written down and read back.
        let kept: Remains = serde_json::from_str(&serde_json::to_string(&start).unwrap()).unwrap();
        assert_eq!(kept, start);
    }

    #[test]
    fn faults_are_named_by_their_codes() {
        let mut t = Tracker::default();
        t.report(&json!({"print": {"gcode_state": "RUNNING", "print_error": 0, "hms": []}}));
        assert!(t.faults().is_empty());
        // The examples in ha-bambulab's notes on the format: a heatbed
        // sensor fault, and a print error for filament that won't feed.
        t.report(&json!({"print": {"print_error": 117473286, "hms": [
            {"attr": 50331904, "code": 65543},
            // Information, and the first-layer inspection, aren't faults.
            {"attr": 50331904, "code": 262151},
            {"attr": 201327360, "code": 196619}
        ]}}));
        let codes: Vec<_> = t.faults().into_iter().map(|f| f.code).collect();
        assert_eq!(codes, ["0700_8006", "HMS_0300_0100_0001_0007"]);
        assert!(
            t.faults()[1]
                .text
                .contains("fatal problem with its motion controller")
        );
        // Cancelling a print by hand isn't one either.
        t.report(&json!({"print": {"print_error": 50348044, "hms": []}}));
        assert!(t.faults().is_empty());
        let mut live = Live::default();
        t.report(&json!({"print": {"print_error": 117473286}}));
        t.live(&mut live);
        assert_eq!(live.faults.len(), 1);
    }

    #[test]
    fn an_end_seen_after_a_restart_is_reported() {
        let mut t = Tracker::default();
        let ev = t.report(
            &json!({"print": {"gcode_state": "FINISH", "subtask_name": "Cube", "task_id": "77"}}),
        );
        assert!(
            matches!(&ev[..], [JobEvent::Ended { key, finished: true, percent: 100, .. }] if key == "task:77:Cube")
        );
    }

    #[test]
    fn skipped_objects_are_noted_with_the_percent_they_were_skipped_at() {
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "RUNNING", "subtask_name": "Earrings",
            "task_id": "9", "mc_percent": 5, "s_obj": []}}),
        );
        t.report(&json!({"print": {"mc_percent": 12, "s_obj": [215]}}));
        // Seen again later, it keeps the percent it was first seen at.
        t.report(&json!({"print": {"mc_percent": 40, "s_obj": [229, 215]}}));
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { skipped, .. }] if *skipped == vec![12, 40]),
            "{ended:?}"
        );
        // The next print starts with none.
        t.report(
            &json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Hooks",
            "task_id": "10", "mc_percent": 0}}),
        );
        let ended = t.report(&json!({"print": {"gcode_state": "FAILED", "mc_percent": 3}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { skipped, .. }] if skipped.is_empty()),
            "{ended:?}"
        );
        // A list left from the last print, in the report that starts the
        // next, isn't the new print's.
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Pins",
            "task_id": "12", "mc_percent": 0, "s_obj": [4, 5]}}),
        );
        t.report(&json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50}}));
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { skipped, .. }] if skipped.is_empty()),
            "{ended:?}"
        );
        // Ids as strings count; a list that isn't one is passed over.
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "RUNNING", "subtask_name": "Tags",
            "task_id": "13", "mc_percent": 10}}),
        );
        t.report(&json!({"print": {"mc_percent": 20, "s_obj": "7"}}));
        t.report(&json!({"print": {"mc_percent": 30, "s_obj": ["8", "x"]}}));
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { skipped, .. }] if *skipped == vec![30]),
            "{ended:?}"
        );
        // Found running after a restart, what it already skipped counts.
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "RUNNING", "subtask_name": "Rings",
            "task_id": "11", "mc_percent": 30, "s_obj": [7]}}),
        );
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { skipped, .. }] if *skipped == vec![30]),
            "{ended:?}"
        );
    }

    #[test]
    fn the_next_plate_is_a_job_of_its_own_without_a_new_task_id() {
        let mut t = Tracker::default();
        t.report(&json!({"print": {"gcode_state": "RUNNING", "subtask_name": "Gift_Bottom", "task_id": "77"}}));
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(matches!(&ended[..], [JobEvent::Ended { name, .. }] if name == "Gift_Bottom"));
        // The next plate's reports don't repeat the task id.
        let started =
            t.report(&json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Gift_Top"}}));
        assert!(
            matches!(&started[..], [JobEvent::Started { key, name, .. }] if name == "Gift_Top" && key == "task:77:Gift_Top"),
            "{started:?}"
        );
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(matches!(&ended[..], [JobEvent::Ended { name, .. }] if name == "Gift_Top"));
    }

    #[test]
    fn the_next_job_arriving_before_it_runs_is_not_its_end() {
        let mut t = Tracker::default();
        t.report(&json!({"print": {"gcode_state": "RUNNING", "subtask_name": "Plate_2", "task_id": "5"}}));
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH"}}));
        assert!(matches!(&ended[..], [JobEvent::Ended { name, .. }] if name == "Plate_2"));
        // The next job's name and id come while the printer still says FINISH.
        let early = t.report(
            &json!({"print": {"gcode_state": "FINISH", "subtask_name": "Plate_3", "task_id": "6"}}),
        );
        assert!(early.is_empty(), "{early:?}");
        let started = t.report(&json!({"print": {"gcode_state": "PREPARE"}}));
        assert!(matches!(&started[..], [JobEvent::Started { key, .. }] if key == "task:6:Plate_3"));
        t.report(&json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50}}));
        // Its real end is reported.
        let ended = t.report(&json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
        assert!(
            matches!(&ended[..], [JobEvent::Ended { key, finished: true, .. }] if key == "task:6:Plate_3"),
            "{ended:?}"
        );
        // And only once.
        assert!(
            t.report(&json!({"print": {"gcode_state": "FINISH"}}))
                .is_empty()
        );
    }

    #[test]
    fn finds_trays() {
        let mut t = Tracker::default();
        t.report(
            &json!({"print": {"gcode_state": "IDLE", "ams": {"ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PLA", "tray_color": "FFFFFFFF"},
            {"id": "1", "tray_type": "PLA", "tray_color": "FFFFFFFF"},
            {"id": "2", "tray_type": "PETG", "tray_color": "112233FF"}]}]}}}),
        );
        let print = SlicedPrint {
            slots: vec![usage(1, "PLA", "#FFFFFF"), usage(2, "petg", "#112233")],
            ..Default::default()
        };
        // Two white PLA trays: no telling which.
        assert_eq!(t.tray_for(&print, 1), None);
        assert_eq!(t.tray_for(&print, 2), Some(2));
        // The printer's own mapping wins.
        t.report(&json!({"print": {"mapping": [1, 2]}}));
        assert_eq!(t.tray_for(&print, 1), Some(1));
    }

    #[test]
    fn finds_files_by_reported_path_and_close_names() {
        let c = file_candidates("Cube", Some("ftp://Cube_PLA.gcode.3mf"));
        assert_eq!(c[0], "/Cube_PLA.gcode.3mf");
        assert_eq!(c[1], "/cache/Cube_PLA.gcode.3mf");
        let c = file_candidates("Cube", Some("/sdcard/model/Cube.3mf"));
        assert_eq!(c[0], "/model/Cube.3mf");
        assert_eq!(
            file_candidates("Cube", Some("/data/Metadata/plate_1.gcode"))[0],
            "/cache/Cube.gcode.3mf"
        );
        let files = vec![
            "Benchy.3mf".to_string(),
            "Spinning_Christmas_Tree_A1, P1 and X1.3mf".to_string(),
            "Spinning.3mf".to_string(),
        ];
        assert_eq!(
            closest_file("Spinning_Christmas_Tree_A1,_P1_and_X1_Tree Parts", &files),
            Some(&files[1])
        );
        assert_eq!(closest_file("Calibration cube", &files), None);

        // Short names match whole words only.
        let files = vec![
            "Maximus.3mf".to_string(),
            "Max_PLA_1h2m.gcode.3mf".to_string(),
        ];
        assert_eq!(closest_file("Max", &files), Some(&files[1]));
        assert_eq!(closest_file("Ma", &files), None);
        let files = vec!["max.3mf".to_string()];
        assert_eq!(closest_file("Max", &files), Some(&files[0]));
    }

    #[test]
    fn labels_and_files() {
        assert_eq!(slot_label(7), "AMS 2 · slot 4");
        assert_eq!(slot_label(129), "AMS HT 2");
        assert_eq!(unit_of(7), Some((1, 3)));
        assert_eq!(unit_of(129), Some((129, 0)));
        assert_eq!(unit_of(254), None);
        assert_eq!(slot_of(1, 3), 7);
        assert_eq!(slot_of(128, 0), 128);
        assert_eq!(slot_label(255), "External spool 2");
        assert_eq!(file_candidates("A", None)[0], "/cache/A.gcode.3mf");
    }
}
