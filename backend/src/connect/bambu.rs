//! Bambu Lab printers on the local network: the printer's MQTT broker
//! (port 8883, user `bblp`, the LAN access code) reports its state on
//! `device/{serial}/report`. Rollcall follows each print from start to end,
//! then reads the grams per filament from the print's 3MF, which it fetches
//! from the printer over FTPS (port 990).

use super::{Live, Tray, ftps::Ftps, mqtt, threemf, tls};
use crate::gcode::SlicedPrint;
use serde_json::Value;
use std::{collections::BTreeSet, sync::Arc, time::Duration};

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
    best_percent: u8,
}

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

/// What a person calls the slot: "AMS 1 slot 2", "AMS HT 1", "External spool".
pub fn slot_label(slot: i16) -> String {
    match slot {
        0..=127 => format!("AMS {} slot {}", slot / 4 + 1, slot % 4 + 1),
        128..=253 => format!("AMS HT {}", slot - 127),
        254 => "External spool".into(),
        _ => format!("External spool {}", slot - 253),
    }
}

fn tray(slot: i16, t: &Value) -> Option<Tray> {
    let filament_type = t.get("tray_type").and_then(text);
    // An empty slot has no type.
    filament_type.as_ref()?;
    Some(Tray {
        slot,
        label: slot_label(slot),
        filament_type,
        color_hex: t.get("tray_color").and_then(tray_color),
        name: t.get("tray_sub_brands").and_then(text),
        tag: tray_tag(t),
    })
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
    fn key(&self) -> Option<String> {
        if let Some(id) = self.task_id.as_deref().filter(|id| *id != "0") {
            return Some(format!("task:{id}"));
        }
        let name = self.name.as_deref()?;
        Some(format!(
            "{name}@{}",
            self.start_time.as_deref().unwrap_or("")
        ))
    }

    fn merge(&mut self, p: &Value) {
        if let Some(s) = p.get("gcode_state").and_then(text) {
            self.state = Some(s.to_ascii_uppercase());
        }
        if let Some(n) = p.get("mc_percent").and_then(int) {
            self.percent = n.clamp(0, 100) as u8;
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
        if let Some(ams) = p.get("ams") {
            if let Some(units) = ams.get("ams").and_then(Value::as_array) {
                let mut trays: Vec<Tray> = self
                    .trays
                    .iter()
                    .filter(|t| t.slot >= 254)
                    .cloned()
                    .collect();
                for unit in units {
                    let Some(id) = unit.get("id").and_then(int) else {
                        continue;
                    };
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
                            trays.push(tr);
                        }
                    }
                }
                self.trays = trays;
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
            for (i, t) in external.into_iter().enumerate() {
                let slot = t.get("id").and_then(int).unwrap_or(254 + i as i64) as i16;
                if let Some(tr) = tray(slot, t) {
                    self.trays.push(tr);
                }
            }
        }
        self.trays.sort_by_key(|t| t.slot);
    }

    /// Takes in one report (the JSON sent on the report topic) and says
    /// whether a print started or ended.
    pub fn report(&mut self, msg: &Value) -> Vec<JobEvent> {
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
        if is_active(&state) {
            if let Some(key) = key
                && (!was_active || self.current.as_ref() != Some(&key))
            {
                self.current = Some(key.clone());
                self.trays_used.clear();
                self.best_percent = 0;
                // The last print's 100% isn't this one's.
                if p.get("mc_percent").is_none() {
                    self.percent = 0;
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
        } else if matches!(state.as_str(), "FINISH" | "FAILED")
            && let Some(key) = key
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
            });
        }
        out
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
        live.print_state = self.state.clone();
        live.job = self.name.clone();
        live.progress = self
            .state
            .as_deref()
            .is_some_and(is_active)
            .then_some(self.percent);
        live.trays = self.trays.clone();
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
    for stem in name_stems(name) {
        for dir in ["/cache/", "/", "/model/"] {
            for ext in [".gcode.3mf", ".3mf"] {
                out.push(format!("{dir}{stem}{ext}"));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// File names a job's name may come from, best first: the name itself, then
/// without a `_plate_2` the printer adds, then cut at each `_` from the end
/// (MakerWorld and Bambu Handy add `_` and the plate's name to the file's).
fn name_stems(name: &str) -> Vec<String> {
    let name = name.trim();
    let mut out = Vec::new();
    if name.is_empty() {
        return out;
    }
    out.push(name.to_string());
    let lower = name.to_ascii_lowercase();
    if let Some(i) = lower.rfind("_plate_")
        && lower[i + 7..].chars().all(|c| c.is_ascii_digit())
        && i > 0
    {
        out.push(name[..i].to_string());
    }
    let mut rest = name;
    for _ in 0..3 {
        let Some(i) = rest.rfind('_') else { break };
        rest = &rest[..i];
        if rest.trim().is_empty() {
            break;
        }
        out.push(rest.to_string());
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(n.clone()));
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
    /// Refuse local network addresses (see `net::tcp_connect`).
    pub public_only: bool,
}

/// Downloads and reads the print's 3MF, saying in the log which file it read
/// and why it couldn't use it.
pub async fn fetch_print(
    config: Arc<rustls::ClientConfig>,
    t: &Target,
    name: &str,
    gcode_file: Option<&str>,
) -> std::io::Result<Option<SlicedPrint>> {
    let plate = gcode_file.and_then(threemf::plate_from);
    let mut ftp = Ftps::login(
        config,
        &t.host,
        t.ftps_port,
        USER,
        &t.access_code,
        t.public_only,
    )
    .await?;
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
    let sliced = threemf::parse(&bytes, plate);
    match &sliced {
        Some(p) => tracing::info!(
            "printer {}: read {name:?} from {path}: {} filament(s)",
            t.host,
            p.slots.len()
        ),
        None => tracing::info!(
            "printer {}: {path} ({} bytes) has no filament amounts for {name:?} \
             (plate {plate:?}, reported file {gcode_file:?}); {}",
            t.host,
            bytes.len(),
            threemf::describe(&bytes)
        ),
    }
    Ok(sliced)
}

/// A connection to the printer's MQTT broker.
pub struct Session {
    client: mqtt::Client<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>,
    ping: tokio::time::Interval,
    quiet: u8,
}

impl Session {
    /// Connects, subscribes to the printer's reports and asks for its full state.
    pub async fn open(config: Arc<rustls::ClientConfig>, t: &Target) -> std::io::Result<Self> {
        let stream = tokio::time::timeout(
            Duration::from_secs(15),
            tls::connect(&config, &t.host, t.mqtt_port, t.public_only),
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
                (0, "AMS 1 slot 1".into()),
                (2, "AMS 1 slot 3".into()),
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
                percent: 55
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

    #[test]
    fn an_end_seen_after_a_restart_is_reported() {
        let mut t = Tracker::default();
        let ev = t.report(
            &json!({"print": {"gcode_state": "FINISH", "subtask_name": "Cube", "task_id": "77"}}),
        );
        assert!(
            matches!(&ev[..], [JobEvent::Ended { key, finished: true, percent: 100, .. }] if key == "task:77")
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
    fn guesses_file_names_from_the_job() {
        assert_eq!(
            name_stems("Max_plate_2"),
            vec!["Max_plate_2", "Max", "Max_plate"]
        );
        assert_eq!(
            name_stems("Candy Cane Puzzle_Candy Cane Base"),
            vec!["Candy Cane Puzzle_Candy Cane Base", "Candy Cane Puzzle"]
        );
        let c = file_candidates("Max_plate_2", None);
        assert!(c.contains(&"/cache/Max.gcode.3mf".to_string()), "{c:?}");
        assert!(c.contains(&"/Max.3mf".to_string()), "{c:?}");
        assert!(name_stems(" ").is_empty());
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
        assert_eq!(slot_label(7), "AMS 2 slot 4");
        assert_eq!(slot_label(255), "External spool 2");
        assert_eq!(file_candidates("A", None)[0], "/cache/A.gcode.3mf");
    }
}
