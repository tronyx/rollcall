//! Klipper printers, through Moonraker's HTTP API: the print history says
//! which prints ended, and the file metadata Moonraker keeps for each one
//! has the slicer's grams per tool.

use crate::{
    gcode::{SlicedPrint, SlotUsage, hex_color, split_values},
    models::{Live, Tray},
};
use rust_decimal::{Decimal, prelude::FromPrimitive};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

/// Moonraker's own port. Mainsail and Fluidd also pass the API through
/// on port 80, so an address with a port is used as it is.
pub const PORT: u16 = 7125;

/// Where Rollcall finds Moonraker.
#[derive(Debug, Clone)]
pub struct Target {
    /// `http://host:7125`, with no trailing slash.
    pub base: String,
    pub api_key: Option<String>,
    /// How often to ask the printer what it's doing.
    pub every: Duration,
    /// How its connections are opened: from Rollcall, as far as the
    /// printer's owner may connect, or through a helper.
    pub dial: Dial,
}

pub use super::http::Error;
use super::{dial::Dial, http::Http};

/// `http://{host}:7125`, or the host's own port if it names one.
pub fn base_url(host: &str) -> String {
    super::http::base_url(host, Some(PORT))
}

/// What the printer is doing now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// `standby`, `printing`, `paused`, `complete`, `cancelled` or `error`.
    pub state: String,
    pub filename: Option<String>,
    pub progress: Option<u8>,
    /// The objects in the file (Klipper's `exclude_object`), and those
    /// excluded while it printed. Only known while the file is loaded:
    /// the history doesn't keep them.
    pub objects: Vec<String>,
    pub excluded: Vec<String>,
}

/// The printer's state as it's built up from Moonraker's reports, which
/// carry only what changed (`print_stats` and `virtual_sdcard`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Watched {
    pub state: String,
    pub filename: Option<String>,
    /// How far through the file, 0 to 1.
    pub progress: f64,
    /// See [`Status::objects`].
    pub objects: Vec<String>,
    pub excluded: Vec<String>,
}

impl Watched {
    /// Takes in a `status` object, whole or in part.
    pub fn merge(&mut self, status: &Value) {
        let stats = &status["print_stats"];
        if let Some(s) = stats["state"].as_str() {
            self.state = s.to_string();
        }
        if let Some(f) = stats["filename"].as_str() {
            self.filename = Some(f.to_string()).filter(|f| !f.is_empty());
        }
        if let Some(p) = status["virtual_sdcard"]["progress"].as_f64() {
            self.progress = p;
        }
        let exclude = &status["exclude_object"];
        if let Some(list) = exclude["objects"].as_array() {
            self.objects = list
                .iter()
                .filter_map(|o| o["name"].as_str().map(str::to_string))
                .collect();
        }
        if let Some(list) = exclude["excluded_objects"].as_array() {
            self.excluded = list
                .iter()
                .filter_map(|o| o.as_str().map(str::to_string))
                .collect();
        }
    }

    pub fn status(&self) -> Status {
        Status {
            state: self.state.clone(),
            filename: self.filename.clone(),
            progress: matches!(self.state.as_str(), "printing" | "paused")
                .then(|| (self.progress * 100.0).round().clamp(0.0, 100.0) as u8),
            objects: self.objects.clone(),
            excluded: self.excluded.clone(),
        }
    }
}

/// One entry of the print history.
#[derive(Debug, Clone, Deserialize)]
pub struct Job {
    pub job_id: String,
    pub filename: String,
    #[serde(default)]
    pub exists: bool,
    /// `in_progress`, `completed`, `cancelled`, `error`, `klippy_shutdown`,
    /// `klippy_disconnect` or `interrupted`.
    pub status: String,
    /// Millimeters pushed through the extruder.
    #[serde(default)]
    pub filament_used: f64,
    #[serde(default)]
    pub metadata: Value,
}

impl Job {
    pub fn ended(&self) -> bool {
        self.status != "in_progress"
    }

    pub fn finished(&self) -> bool {
        self.status == "completed"
    }

    /// The print's name, without folders or the extension.
    pub fn name(&self) -> String {
        let file = self.filename.rsplit('/').next().unwrap_or(&self.filename);
        file.strip_suffix(".gcode")
            .or_else(|| file.strip_suffix(".gco"))
            .or_else(|| file.strip_suffix(".g"))
            .unwrap_or(file)
            .to_string()
    }

    /// The filament it pushed through over the slicer's total, at most
    /// 1.25 (a print can use a little more than the slicer said, not a lot).
    /// None without a total.
    pub fn extruded(&self) -> Option<Decimal> {
        let total = self.metadata.get("filament_total")?.as_f64()?;
        if total <= 0.0 || !self.filament_used.is_finite() {
            return None;
        }
        Decimal::from_f64((self.filament_used / total).clamp(0.0, MOST_EXTRUDED))
    }

    /// What it used of `sliced`: the slicer's grams times what was really
    /// pushed through ([`Job::extruded`]), whether it finished or stopped,
    /// one share for every filament. A finished print without the slicer's
    /// total, or with none pushed through (Moonraker not counting), keeps
    /// its grams; a stopped one without the total can't be told (None).
    /// `objects` is how many objects its file had and how many were
    /// excluded while it printed, when that's known: its count of objects
    /// is the rest, and for a finished print what the excluded objects
    /// saved is the grams it used less than the slicer said.
    pub fn used(
        &self,
        sliced: &SlicedPrint,
        objects: Option<(usize, usize)>,
    ) -> Option<SlicedPrint> {
        let mut used = sliced.clone();
        let share = self
            .extruded()
            .filter(|s| !self.finished() || *s > Decimal::ZERO);
        match share {
            Some(share) => {
                for s in &mut used.slots {
                    s.grams = (s.grams * share).round_dp(2);
                }
                used.slots.retain(|s| s.grams > Decimal::ZERO);
            }
            None if self.finished() => {}
            None => return None,
        }
        if let Some((all, excluded)) = objects.filter(|(all, _)| *all > 0) {
            let left = all.saturating_sub(excluded);
            used.objects = i32::try_from(left).ok().filter(|n| *n > 0);
            used.objects_skipped = i32::try_from(excluded).unwrap_or(i32::MAX);
            if excluded > 0 && self.finished() && share.is_some() {
                let total = |p: &SlicedPrint| p.slots.iter().map(|s| s.grams).sum::<Decimal>();
                // What the whole print used less than sliced, not only the
                // excluded objects: Klipper doesn't say which used what.
                used.skipped_grams =
                    Some(total(sliced) - total(&used)).filter(|g| *g > Decimal::ZERO);
            }
        }
        Some(used)
    }

    /// How far it got, from the filament pushed against the slicer's total.
    pub fn percent(&self) -> Option<u8> {
        if self.finished() {
            return Some(100);
        }
        let total = self.metadata.get("filament_total")?.as_f64()?;
        if total <= 0.0 {
            return None;
        }
        Some(
            (self.filament_used / total * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8,
        )
    }
}

/// The most of the slicer's filament a print is taken to have used, as a
/// share: past this the count is off, not the print.
const MOST_EXTRUDED: f64 = 1.25;

/// The slicer's grams per filament. Snapmaker's own Moonraker, on the U1,
/// calls it `filament_weight`.
fn weights_of(m: &Value) -> Option<&Vec<Value>> {
    ["filament_weights", "filament_weight"]
        .iter()
        .find_map(|k| m.get(*k).and_then(Value::as_array))
}

/// The grams per tool, from the metadata Moonraker read out of the G-code.
/// Slicer filament N runs on tool N-1, as with the `T` commands.
pub fn sliced_from_metadata(m: &Value) -> Option<SlicedPrint> {
    let weights: Vec<f64> = match weights_of(m) {
        Some(w) if !w.is_empty() => w.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect(),
        _ => vec![m.get("filament_weight_total")?.as_f64()?],
    };
    let list = |key: &str| -> Vec<String> {
        match m.get(key) {
            Some(Value::String(s)) => split_values(s),
            Some(Value::Array(a)) => a
                .iter()
                .map(|v| v.as_str().unwrap_or_default().to_string())
                .collect(),
            _ => Vec::new(),
        }
    };
    let (types, names, colors) = (
        list("filament_type"),
        list("filament_name"),
        // `filament_colour` on a Snapmaker U1.
        match list("filament_colors") {
            c if c.is_empty() => list("filament_colour"),
            c => c,
        },
    );
    let nonempty = |v: Option<&String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let slicer = match (
        m.get("slicer").and_then(Value::as_str),
        m.get("slicer_version").and_then(Value::as_str),
    ) {
        (Some(s), Some(v)) => Some(format!("{s} {v}")),
        (Some(s), None) => Some(s.to_string()),
        _ => None,
    };
    let slots: Vec<SlotUsage> = weights
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let grams = Decimal::from_f64(*g)?.round_dp(2);
            (grams > Decimal::ZERO).then(|| SlotUsage {
                slot: i as i16 + 1,
                grams,
                profile: nonempty(names.get(i)),
                filament_type: nonempty(types.get(i)),
                color_hex: colors.get(i).and_then(|c| hex_color(c)),
            })
        })
        .collect();
    (!slots.is_empty()).then_some(SlicedPrint {
        slicer,
        printer: None,
        slots,
        duration_s: m
            .get("estimated_time")
            .and_then(Value::as_f64)
            .filter(|t| *t > 0.0)
            .map(|t| t.round() as i64),
        ..Default::default()
    })
}

/// The printer's tools, from the slicer's filaments in the last job.
pub fn trays(tools: usize, m: &Value) -> Vec<Tray> {
    let tools = tools.max(weights_of(m).map_or(0, Vec::len));
    super::http::tool_trays(tools, sliced_from_metadata(m).as_ref())
}

/// A Snapmaker U1's text for "nothing here".
fn named(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
        .map(str::to_string)
}

/// An RFID tag's UID as hex: a list of bytes, or a number. None for a
/// toolhead without a tag, which reads as zeros.
fn tag_uid(v: &Value) -> Option<String> {
    let hex = match v {
        Value::Array(bytes) => bytes
            .iter()
            .map(|b| b.as_u64().map(|b| format!("{:02X}", b & 0xFF)))
            .collect::<Option<String>>()?,
        Value::Number(n) => format!("{:X}", n.as_u64()?),
        Value::String(s) => s.trim().to_ascii_uppercase(),
        _ => return None,
    };
    (!hex.is_empty() && hex.chars().any(|c| c != '0')).then_some(hex)
}

/// What is in each toolhead of a Snapmaker U1, from its `print_task_config`
/// (the filament the screen shows, read from the spool's tag or set by
/// hand) and `filament_detect` (the tag itself). Empty for a printer
/// without them.
pub fn snapmaker_trays(status: &Value) -> Vec<Tray> {
    let config = &status["print_task_config"];
    let Some(types) = config["filament_type"].as_array() else {
        return Vec::new();
    };
    (0..types.len())
        .map(|i| {
            let at = |key: &str| &config[key][i];
            let mut tray = Tray {
                slot: i as i16,
                label: format!("Tool T{i}"),
                ..Default::default()
            };
            if at("filament_exist").as_bool() == Some(false) {
                return tray;
            }
            let kind = named(at("filament_type"));
            let name: Vec<String> = [
                at("filament_vendor"),
                at("filament_type"),
                at("filament_sub_type"),
            ]
            .into_iter()
            .filter_map(named)
            .collect();
            tray.name = (!name.is_empty()).then(|| name.join(" "));
            tray.color_hex = at("filament_color_rgba")
                .as_str()
                .and_then(|c| c.get(..6))
                .and_then(hex_color)
                .filter(|_| kind.is_some());
            tray.filament_type = kind;
            tray.tag = tag_uid(&status["filament_detect"]["info"][i]["CARD_UID"]);
            tray
        })
        .collect()
}

/// Which toolhead each slicer filament prints on, from the 0: Snapmaker's
/// `extruder_map_table`. Empty for a printer without one.
pub fn extruder_map(status: &Value) -> Vec<usize> {
    status["print_task_config"]["extruder_map_table"]
        .as_array()
        .map(|m| m.iter().map(|t| t.as_u64().unwrap_or(0) as usize).collect())
        .unwrap_or_default()
}

/// The grams moved from slicer filaments to the toolheads they print on,
/// adding up filaments that share one. With no map, slicer filament N is
/// still tool N-1.
pub fn on_toolheads(mut print: SlicedPrint, map: &[usize]) -> SlicedPrint {
    if map.is_empty() {
        return print;
    }
    let mut slots: Vec<SlotUsage> = Vec::new();
    for mut s in std::mem::take(&mut print.slots) {
        if let Some(tool) = map.get(s.slot as usize - 1) {
            s.slot = *tool as i16 + 1;
        }
        match slots.iter_mut().find(|t| t.slot == s.slot) {
            Some(t) => t.grams += s.grams,
            None => slots.push(s),
        }
    }
    slots.sort_by_key(|s| s.slot);
    print.slots = slots;
    print
}

/// What Klipper has: how many extruders, and whether it's a Snapmaker U1
/// with its toolhead filament objects.
#[derive(Debug, Clone, Copy)]
pub struct Klipper {
    pub tools: usize,
    pub snapmaker: bool,
}

/// Talks to one Moonraker.
pub struct Client {
    http: Http,
    target: Target,
}

impl Client {
    /// Asks the way `target.dial` says: directly, with a client made for
    /// how far the printer's owner may connect (see `http::client_within`),
    /// or through a helper.
    pub fn new(target: Target) -> Self {
        let http = Http::through(&target.dial, &target.base);
        Self { http, target }
    }

    /// How often the printer is asked; also the wait before trying again.
    pub fn every(&self) -> std::time::Duration {
        self.target.every
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<reqwest::Response, Error> {
        let mut url = format!("{}{path}", self.target.base);
        if !query.is_empty() {
            url = reqwest::Url::parse_with_params(&url, query)
                .map_err(|e| Error::Other(e.to_string()))?
                .into();
        }
        let key = self.target.api_key.as_deref();
        let headers: Vec<_> = key.map(|key| ("X-Api-Key", key)).into_iter().collect();
        Ok(self.http.get(&url, &headers).await?.error_for_status()?)
    }

    async fn json(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Error> {
        let v = super::http::json(self.get(path, query).await?).await?;
        Ok(v.get("result").cloned().unwrap_or(v))
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let v = self
            .json(
                "/printer/objects/query?print_stats&virtual_sdcard&exclude_object",
                &[],
            )
            .await?;
        let mut watched = Watched::default();
        watched.merge(&v["status"]);
        Ok(watched.status())
    }

    /// A token good for opening one WebSocket, for a Moonraker that wants
    /// its API key: the key itself can't go on a WebSocket request.
    pub async fn oneshot_token(&self) -> Result<String, Error> {
        match self.json("/access/oneshot_token", &[]).await? {
            Value::String(token) if !token.is_empty() => Ok(token),
            _ => Err(Error::Other("Moonraker gave no token".into())),
        }
    }

    /// How many extruders Klipper has, and whether it's a Snapmaker U1.
    pub async fn klipper(&self) -> Result<Klipper, Error> {
        let v = self.json("/printer/objects/list", &[]).await?;
        let objects: Vec<&str> = v["objects"]
            .as_array()
            .map(|o| o.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        Ok(Klipper {
            tools: objects
                .iter()
                .filter(|n| {
                    n.strip_prefix("extruder")
                        .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit()))
                })
                .count()
                .max(1),
            snapmaker: objects.contains(&"print_task_config"),
        })
    }

    /// A Snapmaker U1's toolhead filament objects, as one `status`.
    pub async fn snapmaker(&self) -> Result<Value, Error> {
        let v = self
            .json(
                "/printer/objects/query?print_task_config&filament_detect",
                &[],
            )
            .await?;
        Ok(v["status"].clone())
    }

    /// The latest jobs, newest first.
    pub async fn history(&self, limit: u32) -> Result<Vec<Job>, Error> {
        let limit = limit.to_string();
        let v = self
            .json(
                "/server/history/list",
                &[("limit", limit.as_str()), ("order", "desc")],
            )
            .await?;
        serde_json::from_value(v["jobs"].clone()).map_err(|e| Error::Other(e.to_string()))
    }

    /// Reads the grams from the G-code itself, for a file Moonraker had no
    /// weights for. Only the comment lines are kept while it downloads.
    pub async fn download(&self, filename: &str) -> Result<Option<SlicedPrint>, Error> {
        let path: String = filename
            .split('/')
            .map(|p| url::form_urlencoded::byte_serialize(p.as_bytes()).collect::<String>())
            .collect::<Vec<_>>()
            .join("/")
            .replace('+', "%20");
        let res = self
            .get(&format!("/server/files/gcodes/{path}"), &[])
            .await?;
        super::http::read_print(res).await
    }
}

/// Fills in what the person sees about the printer.
pub fn live(live: &mut Live, status: &Status, trays: Vec<Tray>) {
    live.print_state = Some(status.state.clone()).filter(|s| !s.is_empty());
    if status.filename.is_some() {
        live.job = status.filename.clone();
    }
    live.progress = status.progress;
    live.trays = trays;
}

/// What to do with the history: the jobs to log, oldest first, and the job
/// to remember as the last one seen. `seen` is the last job handled before,
/// `""` when the printer had none, and `None` on the first connection, when
/// older jobs are left alone.
pub fn plan<'a>(jobs: &'a [Job], seen: Option<&str>) -> (Vec<&'a Job>, Option<&'a str>) {
    let Some(seen) = seen else {
        // The newest finished job marks where to start.
        let mark = jobs.iter().find(|j| j.ended()).map(|j| j.job_id.as_str());
        return (Vec::new(), mark.or(Some("")));
    };
    let newer: Vec<&Job> = jobs.iter().take_while(|j| j.job_id != seen).collect();
    // Klipper runs one print at a time; one still running holds back the
    // ones after it, which there are none of.
    let todo: Vec<&Job> = newer.into_iter().rev().take_while(|j| j.ended()).collect();
    (todo, None)
}

/// Whether `seen` is still in the history, so `plan` can trust it.
pub fn knows(jobs: &[Job], seen: &str) -> bool {
    seen.is_empty() || jobs.iter().any(|j| j.job_id == seen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn job(id: &str, status: &str) -> Job {
        serde_json::from_value(json!({
            "job_id": id, "filename": "parts/Cube.gcode", "exists": true,
            "status": status, "filament_used": 1000.0,
            "metadata": {"filament_total": 4000.0, "filament_weight_total": 12.0}
        }))
        .unwrap()
    }

    #[test]
    fn addresses_get_the_moonraker_port() {
        assert_eq!(base_url("192.168.1.9"), "http://192.168.1.9:7125");
        assert_eq!(base_url("voron.local:80"), "http://voron.local:80");
        assert_eq!(base_url("fe80::1"), "http://[fe80::1]:7125");
        assert_eq!(base_url("[fe80::1]:7125"), "http://[fe80::1]:7125");
    }

    #[test]
    fn grams_per_tool_from_metadata() {
        let p = sliced_from_metadata(&json!({
            "slicer": "OrcaSlicer", "slicer_version": "2.3.1",
            "filament_weights": [10.5, 0.0, 2.25],
            "filament_type": "PLA;PLA;PETG",
            "filament_name": "\"Generic PLA\";\"Generic PLA\";\"Generic PETG\"",
            "filament_colors": ["#FF0000", "#00FF00", "#0000ff"]
        }))
        .unwrap();
        assert_eq!(p.slicer.as_deref(), Some("OrcaSlicer 2.3.1"));
        assert_eq!(p.slots.len(), 2);
        assert_eq!(p.slots[0].slot, 1);
        assert_eq!(p.slots[1].slot, 3);
        assert_eq!(p.slots[1].grams, Decimal::new(225, 2));
        assert_eq!(p.slots[1].filament_type.as_deref(), Some("PETG"));
        assert_eq!(p.slots[1].profile.as_deref(), Some("Generic PETG"));
        assert_eq!(p.slots[1].color_hex.as_deref(), Some("#0000FF"));

        let one = sliced_from_metadata(&json!({"filament_weight_total": 27.32})).unwrap();
        assert_eq!(one.slots[0].slot, 1);
        assert_eq!(one.slots[0].grams, Decimal::new(2732, 2));
        assert!(sliced_from_metadata(&json!({"filament_total": 100.0})).is_none());
    }

    #[test]
    fn a_cancelled_job_counts_its_share() {
        let j = job("2", "cancelled");
        assert_eq!(j.percent(), Some(25));
        assert_eq!(j.name(), "Cube");
        assert_eq!(job("3", "completed").percent(), Some(100));
    }

    fn with_used(status: &str, used: f64, total: Option<f64>) -> Job {
        let mut j = job("5", status);
        j.filament_used = used;
        match total {
            Some(t) => j.metadata["filament_total"] = json!(t),
            None => {
                j.metadata.as_object_mut().unwrap().remove("filament_total");
            }
        }
        j
    }

    #[test]
    fn what_was_pushed_through_scales_the_grams() {
        let sliced = sliced_from_metadata(&json!({"filament_weights": [20.0, 4.0]})).unwrap();
        let grams = |p: &SlicedPrint| p.slots.iter().map(|s| s.grams).collect::<Vec<_>>();
        // A finished print that used 90% of what the slicer said.
        let p = with_used("completed", 900.0, Some(1000.0))
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(1800, 2), Decimal::new(360, 2)]);
        assert_eq!(p.skipped_grams, None, "nothing excluded");
        // A cancelled one, the same way and only once.
        let p = with_used("cancelled", 250.0, Some(1000.0))
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(500, 2), Decimal::new(100, 2)]);
        // At most 1.25 times the slicer's.
        let p = with_used("completed", 5000.0, Some(1000.0))
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(2500, 2), Decimal::new(500, 2)]);
        // No total: a finished print keeps its grams, a stopped one can't be told.
        let p = with_used("completed", 900.0, None)
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(2000, 2), Decimal::new(400, 2)]);
        let p = with_used("completed", 900.0, Some(0.0))
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(2000, 2), Decimal::new(400, 2)]);
        // Nothing counted as pushed through a finished print: Moonraker
        // wasn't counting, so it keeps its grams.
        let p = with_used("completed", 0.0, Some(1000.0))
            .used(&sliced, None)
            .unwrap();
        assert_eq!(grams(&p), [Decimal::new(2000, 2), Decimal::new(400, 2)]);
        assert!(
            with_used("cancelled", 900.0, None)
                .used(&sliced, None)
                .is_none()
        );
    }

    #[test]
    fn excluded_objects_lower_the_objects_and_grams() {
        let sliced = sliced_from_metadata(&json!({"filament_weights": [20.0]})).unwrap();
        // 4 objects, 1 excluded part way: 95% of the filament went through.
        let p = with_used("completed", 950.0, Some(1000.0))
            .used(&sliced, Some((4, 1)))
            .unwrap();
        assert_eq!(p.objects, Some(3));
        assert_eq!(p.objects_skipped, 1);
        assert_eq!(p.slots[0].grams, Decimal::new(1900, 2));
        assert_eq!(p.skipped_grams, Some(Decimal::new(100, 2)));
        assert_eq!(p.skipped_at, None);
        // None excluded: all the objects count.
        let p = with_used("completed", 1000.0, Some(1000.0))
            .used(&sliced, Some((4, 0)))
            .unwrap();
        assert_eq!(
            (p.objects, p.objects_skipped, p.skipped_grams),
            (Some(4), 0, None)
        );
        // Stopped: what it saved can't be told from what it never reached.
        let p = with_used("cancelled", 500.0, Some(1000.0))
            .used(&sliced, Some((4, 1)))
            .unwrap();
        assert_eq!(
            (p.objects, p.objects_skipped, p.skipped_grams),
            (Some(3), 1, None)
        );
        // It used as much as sliced, or more: no grams less to tell.
        let p = with_used("completed", 1100.0, Some(1000.0))
            .used(&sliced, Some((4, 1)))
            .unwrap();
        assert_eq!((p.objects, p.skipped_grams), (Some(3), None));
    }

    #[test]
    fn the_objects_in_the_file_are_followed() {
        let mut w = Watched::default();
        w.merge(
            &json!({"print_stats": {"state": "printing", "filename": "Rings.gcode"},
            "exclude_object": {"objects": [{"name": "RING_1"}, {"name": "RING_2"}],
                               "excluded_objects": [], "current_object": "RING_1"}}),
        );
        w.merge(&json!({"exclude_object": {"excluded_objects": ["RING_2"]}}));
        let s = w.status();
        assert_eq!(s.objects, ["RING_1", "RING_2"]);
        assert_eq!(s.excluded, ["RING_2"]);
        // A report without them leaves them as they were.
        w.merge(&json!({"virtual_sdcard": {"progress": 0.5}}));
        assert_eq!(w.status().excluded, ["RING_2"]);
    }

    #[test]
    fn only_new_jobs_are_logged() {
        let jobs = vec![
            job("0004", "in_progress"),
            job("0003", "completed"),
            job("0002", "cancelled"),
            job("0001", "completed"),
        ];
        // First connection: start after the newest finished job.
        let (todo, mark) = plan(&jobs, None);
        assert!(todo.is_empty());
        assert_eq!(mark, Some("0003"));
        // Later: the jobs since, oldest first, none still running.
        let (todo, _) = plan(&jobs, Some("0001"));
        let ids: Vec<&str> = todo.iter().map(|j| j.job_id.as_str()).collect();
        assert_eq!(ids, ["0002", "0003"]);
        assert!(plan(&jobs, Some("0003")).0.is_empty());
        // A printer with no history yet logs its first print.
        assert_eq!(plan(&[], None).1, Some(""));
        assert_eq!(plan(&jobs[1..2], Some("")).0.len(), 1);
        assert!(knows(&jobs, "0002") && knows(&jobs, "") && !knows(&jobs, "0009"));
    }

    #[test]
    fn a_snapmaker_names_its_grams_and_colors_its_own_way() {
        let p = sliced_from_metadata(&json!({
            "filament_weight": [4.5, 0.0, 12.25],
            "filament_colour": "#FF0000;#00FF00;#0000FF",
            "filament_type": "PLA;PLA;PETG"
        }))
        .unwrap();
        assert_eq!(p.slots.len(), 2);
        assert_eq!(p.slots[1].slot, 3);
        assert_eq!(p.slots[1].grams, Decimal::new(1225, 2));
        assert_eq!(p.slots[1].color_hex.as_deref(), Some("#0000FF"));
        assert_eq!(
            trays(1, &json!({"filament_weight": [1.0, 2.0, 3.0]})).len(),
            3
        );
    }

    fn u1() -> Value {
        json!({
            "print_task_config": {
                "filament_vendor": ["Snapmaker", "NONE", "Elegoo", "NONE"],
                "filament_type": ["PLA", "NONE", "PETG", "NONE"],
                "filament_sub_type": ["Matte", "NONE", "NONE", "NONE"],
                "filament_color_rgba": ["1E1E1EFF", "FFFFFFFF", "00FF0080", "FFFFFFFF"],
                "filament_exist": [true, false, true, false],
                "extruder_map_table": [2, 0, 1, 3, 0, 0]
            },
            "filament_detect": {
                "info": [
                    {"CARD_UID": [4, 161, 178, 10], "WEIGHT": 1000},
                    {"CARD_UID": 0},
                    {"CARD_UID": []},
                    {"CARD_UID": [0, 0, 0, 0]}
                ]
            }
        })
    }

    #[test]
    fn a_snapmaker_says_what_is_in_each_toolhead() {
        let t = snapmaker_trays(&u1());
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].label, "Tool T0");
        assert_eq!(t[0].filament_type.as_deref(), Some("PLA"));
        assert_eq!(t[0].name.as_deref(), Some("Snapmaker PLA Matte"));
        assert_eq!(t[0].color_hex.as_deref(), Some("#1E1E1E"));
        assert_eq!(t[0].tag.as_deref(), Some("04A1B20A"));
        // An empty toolhead shows nothing, even with the screen's defaults.
        assert_eq!(t[1].slot, 1);
        assert!(t[1].filament_type.is_none() && t[1].color_hex.is_none() && t[1].name.is_none());
        assert_eq!(t[2].name.as_deref(), Some("Elegoo PETG"));
        assert!(t[2].tag.is_none());
        assert!(t[3].tag.is_none());
        assert!(snapmaker_trays(&json!({})).is_empty());
    }

    #[test]
    fn a_snapmaker_prints_each_filament_on_the_toolhead_it_maps_to() {
        let map = extruder_map(&u1());
        assert_eq!(map, vec![2, 0, 1, 3, 0, 0]);
        let p = sliced_from_metadata(&json!({
            "filament_weight": [10.0, 2.5, 0.0, 0.0, 1.5],
            "filament_colour": "#FF0000;#00FF00;#000000;#000000;#0000FF",
            "filament_type": "PLA;PETG;PLA;PLA;TPU"
        }))
        .unwrap();
        let p = on_toolheads(p, &map);
        // Filament 1 on T2, 2 on T0, 5 on T0 too: slots count from 1.
        let got: Vec<(i16, Decimal)> = p.slots.iter().map(|s| (s.slot, s.grams)).collect();
        assert_eq!(
            got,
            vec![(1, Decimal::new(40, 1)), (3, Decimal::new(100, 1))]
        );
        assert_eq!(p.slots[0].filament_type.as_deref(), Some("PETG"));
        // No map: as it was.
        let q = sliced_from_metadata(&json!({"filament_weight": [1.0, 2.0]})).unwrap();
        assert_eq!(on_toolheads(q.clone(), &[]).slots, q.slots);
    }
}
