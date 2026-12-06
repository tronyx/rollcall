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
    /// Refuse local network addresses and redirects.
    pub public_only: bool,
}

pub use super::http::Error;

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
}

/// The printer's state as it's built up from Moonraker's reports, which
/// carry only what changed (`print_stats` and `virtual_sdcard`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Watched {
    pub state: String,
    pub filename: Option<String>,
    /// How far through the file, 0 to 1.
    pub progress: f64,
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
    }

    pub fn status(&self) -> Status {
        Status {
            state: self.state.clone(),
            filename: self.filename.clone(),
            progress: matches!(self.state.as_str(), "printing" | "paused")
                .then(|| (self.progress * 100.0).round().clamp(0.0, 100.0) as u8),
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

/// The grams per tool, from the metadata Moonraker read out of the G-code.
/// Slicer filament N runs on tool N-1, as with the `T` commands.
pub fn sliced_from_metadata(m: &Value) -> Option<SlicedPrint> {
    let weights: Vec<f64> = match m.get("filament_weights").and_then(Value::as_array) {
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
        list("filament_colors"),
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
    })
}

/// The printer's tools, from the slicer's filaments in the last job.
pub fn trays(tools: usize, m: &Value) -> Vec<Tray> {
    let tools = tools.max(
        m.get("filament_weights")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
    );
    super::http::tool_trays(tools, sliced_from_metadata(m).as_ref())
}

/// Talks to one Moonraker.
pub struct Client {
    http: reqwest::Client,
    target: Target,
}

impl Client {
    pub fn new(target: Target) -> Self {
        Self::with_http(target.clone(), super::http::client(target.public_only))
    }

    /// With a client made for how far the printer's owner may connect
    /// (see `http::client_within`).
    pub fn with_http(target: Target, http: reqwest::Client) -> Self {
        Self { http, target }
    }

    /// How often the printer is asked; also the wait before trying again.
    pub fn every(&self) -> std::time::Duration {
        self.target.every
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<reqwest::Response, Error> {
        let mut req = self
            .http
            .get(format!("{}{path}", self.target.base))
            .query(query);
        if let Some(key) = &self.target.api_key {
            req = req.header("X-Api-Key", key);
        }
        Ok(req.send().await?.error_for_status()?)
    }

    async fn json(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Error> {
        let v = super::http::json(self.get(path, query).await?).await?;
        Ok(v.get("result").cloned().unwrap_or(v))
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let v = self
            .json("/printer/objects/query?print_stats&virtual_sdcard", &[])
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

    /// How many extruders Klipper has.
    pub async fn tools(&self) -> Result<usize, Error> {
        let v = self.json("/printer/objects/list", &[]).await?;
        Ok(v["objects"].as_array().map_or(1, |o| {
            o.iter()
                .filter_map(Value::as_str)
                .filter(|n| {
                    n.strip_prefix("extruder")
                        .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit()))
                })
                .count()
                .max(1)
        }))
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
}
