//! Printers run by OctoPrint, through its HTTP API with an application key
//! (`X-Api-Key`): `/api/job` says what is printing and how far it got, and
//! carries OctoPrint's own analysis of the file, the filament each tool
//! takes as a length and a volume. Rollcall turns that into grams with the
//! diameter and density of the filament on the tool.

use super::{
    dial::Dial,
    http::{self, Error, Http},
};
use crate::models::{Heater, Live, Telemetry, Tray};
use rust_decimal::{Decimal, prelude::FromPrimitive};
use serde_json::Value;
use std::time::Duration;

/// Where Rollcall finds OctoPrint.
#[derive(Debug, Clone)]
pub struct Target {
    /// `http://host`, with no trailing slash. OctoPi answers on port 80;
    /// OctoPrint by itself on 5000, which the address then names.
    pub base: String,
    pub api_key: String,
    /// How often to ask what the printer is doing.
    pub every: Duration,
    /// How its connections are opened: from Rollcall, as far as the
    /// printer's owner may connect, or through a connector.
    pub dial: Dial,
}

/// The filament one tool takes for the job, by OctoPrint's analysis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolUse {
    /// The tool's index: `tool0` is 0.
    pub tool: i16,
    pub length_mm: f64,
    /// 0 when OctoPrint gave only the length.
    pub volume_cm3: f64,
}

/// What `/api/job` says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Job {
    /// `Operational`, `Printing`, `Pausing`, `Paused`, `Cancelling`,
    /// `Error`, `Offline` and a few more.
    pub state: String,
    /// The file's path in OctoPrint's storage, when one is selected.
    pub path: Option<String>,
    /// `local` or `sdcard`.
    pub origin: Option<String>,
    /// Percent done, 0 to 100.
    pub completion: Option<f64>,
    pub filament: Vec<ToolUse>,
    /// Seconds the print has run.
    pub print_time: Option<i64>,
    /// Seconds OctoPrint thinks are left.
    pub print_time_left: Option<i64>,
}

impl Job {
    /// A print is under way, even while it's paused or being cancelled.
    pub fn busy(&self) -> bool {
        let s = self.state.to_ascii_lowercase();
        self.path.is_some()
            && [
                "printing",
                "paus",
                "resum",
                "cancel",
                "finishing",
                "starting",
            ]
            .iter()
            .any(|p| s.starts_with(p))
    }

    /// The print is under way but paused, or pausing.
    pub fn paused(&self) -> bool {
        self.busy() && self.state.to_ascii_lowercase().starts_with("paus")
    }

    /// OctoPrint lost the printer, or the printer reported an error.
    pub fn failed(&self) -> bool {
        let s = self.state.to_ascii_lowercase();
        s.starts_with("error") || s.starts_with("offline after error")
    }

    /// The print's name, without folders or the extension.
    pub fn name(&self) -> String {
        name_of(self.path.as_deref().unwrap_or_default())
    }

    pub fn from_json(v: &Value) -> Self {
        let file = &v["job"]["file"];
        let filament = match &v["job"]["filament"] {
            Value::Object(tools) => {
                let one = |tool: i16, t: &Value| {
                    let length_mm = t["length"].as_f64().unwrap_or(0.0);
                    let volume_cm3 = t["volume"].as_f64().unwrap_or(0.0);
                    (length_mm > 0.0 || volume_cm3 > 0.0).then_some(ToolUse {
                        tool,
                        length_mm,
                        volume_cm3,
                    })
                };
                // Old versions give one tool's numbers without its name.
                if tools.contains_key("length") || tools.contains_key("volume") {
                    one(0, &v["job"]["filament"]).into_iter().collect()
                } else {
                    let mut out: Vec<ToolUse> = tools
                        .iter()
                        .filter_map(|(k, t)| one(k.strip_prefix("tool")?.parse().ok()?, t))
                        .filter(|t| (0..=15).contains(&t.tool))
                        .collect();
                    out.sort_by_key(|t| t.tool);
                    out
                }
            }
            _ => Vec::new(),
        };
        Self {
            state: v["state"].as_str().unwrap_or_default().trim().to_string(),
            path: file["path"]
                .as_str()
                .or_else(|| file["name"].as_str())
                .filter(|p| !p.is_empty())
                .map(str::to_string),
            origin: file["origin"].as_str().map(str::to_string),
            completion: v["progress"]["completion"]
                .as_f64()
                .filter(|c| c.is_finite())
                .map(|c| c.clamp(0.0, 100.0)),
            filament,
            print_time: seconds(&v["progress"]["printTime"]),
            print_time_left: seconds(&v["progress"]["printTimeLeft"]),
        }
    }
}

/// Whole seconds from a finite, non-negative number.
fn seconds(v: &Value) -> Option<i64> {
    v.as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f.round() as i64)
}

/// A finite number.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|f| f.is_finite())
}

/// What `/api/printer` says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrinterReport {
    /// The printer's own state, like `Operational` or `Printing`.
    pub state: Option<String>,
    pub telemetry: Telemetry,
}

impl PrinterReport {
    pub fn from_json(v: &Value) -> Self {
        let temps = &v["temperature"];
        let heater = |t: &Value| Some(Heater::new(number(&t["actual"])?, number(&t["target"])));
        let mut tools: Vec<(i16, Heater)> = temps
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, t)| {
                let n: i16 = k.strip_prefix("tool")?.parse().ok()?;
                Some((n, heater(t)?))
            })
            .filter(|(n, _)| (0..=15).contains(n))
            .collect();
        tools.sort_by_key(|t| t.0);
        Self {
            state: v["state"]["text"].as_str().map(str::to_string),
            telemetry: Telemetry {
                nozzles: tools.into_iter().map(|t| t.1).collect(),
                bed: heater(&temps["bed"]),
                chamber: heater(&temps["chamber"]),
                ..Telemetry::default()
            },
        }
    }
}

/// A file's name without folders or the extension.
pub fn name_of(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    [".gcode", ".gco", ".g"]
        .iter()
        .find_map(|ext| {
            let cut = file.len().checked_sub(ext.len())?;
            (file.is_char_boundary(cut) && file[cut..].eq_ignore_ascii_case(ext))
                .then(|| file[..cut].to_string())
        })
        .unwrap_or_else(|| file.to_string())
}

/// How far a print got, as a whole percent.
pub fn percent(completion: f64) -> u8 {
    completion.round().clamp(0.0, 100.0) as u8
}

/// The grams of a tool's filament: its volume times the density, with the
/// volume worked out from the length and the filament's diameter when
/// OctoPrint gave only the length. None without a density to go by.
pub fn grams(
    usage: &ToolUse,
    diameter_mm: Decimal,
    density_g_cm3: Option<Decimal>,
) -> Option<Decimal> {
    let density = density_g_cm3.filter(|d| *d > Decimal::ZERO)?;
    let volume_cm3 = if usage.volume_cm3 > 0.0 {
        Decimal::from_f64(usage.volume_cm3)?
    } else {
        let d = diameter_mm.to_string().parse::<f64>().ok()?;
        // mm³ to cm³.
        Decimal::from_f64(std::f64::consts::PI * (d / 2.0).powi(2) * usage.length_mm / 1000.0)?
    };
    let grams = (volume_cm3 * density).round_dp(2);
    (grams > Decimal::ZERO).then_some(grams)
}

/// Talks to one OctoPrint.
pub struct Client {
    http: Http,
    target: Target,
}

impl Client {
    /// Asks the way `target.dial` says: directly, with a client made for
    /// how far the printer's owner may connect (see `http::client_within`),
    /// or through a connector.
    pub fn new(target: Target) -> Self {
        let http = Http::through(&target.dial, &target.base);
        Self { http, target }
    }

    /// How often the printer is asked; also the wait before trying again.
    pub fn every(&self) -> Duration {
        self.target.every
    }

    async fn get(&self, path: &str) -> Result<reqwest::Response, Error> {
        let url = format!("{}{path}", self.target.base);
        let headers = [("X-Api-Key", self.target.api_key.as_str())];
        self.http.get(&url, &headers).await
    }

    async fn json(&self, path: &str) -> Result<Value, Error> {
        http::json(self.get(path).await?.error_for_status()?).await
    }

    /// The job OctoPrint has selected or is printing.
    pub async fn job(&self) -> Result<Job, Error> {
        Ok(Job::from_json(&self.json("/api/job").await?))
    }

    /// The printer's own state, like `Operational` or `Printing`, and its
    /// temperatures. Empty when OctoPrint runs but isn't connected to the
    /// printer, which it answers with 409.
    pub async fn printer(&self) -> Result<PrinterReport, Error> {
        let res = self.get("/api/printer?exclude=sd").await?;
        if res.status().as_u16() == 409 {
            return Ok(PrinterReport::default());
        }
        let v = http::json(res.error_for_status()?).await?;
        Ok(PrinterReport::from_json(&v))
    }

    /// How many extruders the printer profile in use has.
    pub async fn tools(&self) -> Result<usize, Error> {
        let v = self.json("/api/printerprofiles").await?;
        let count = v["profiles"]
            .as_object()
            .and_then(|profiles| {
                profiles
                    .values()
                    .find(|p| p["current"].as_bool() == Some(true))
                    .or_else(|| {
                        profiles
                            .values()
                            .find(|p| p["default"].as_bool() == Some(true))
                    })
            })
            .and_then(|p| p["extruder"]["count"].as_u64())
            .unwrap_or(1);
        Ok((count as usize).clamp(1, 16))
    }
}

/// Fills in what the person sees about the printer.
pub fn live(live: &mut Live, job: &Job, printer: &PrinterReport, trays: Vec<Tray>) {
    live.print_state = Some(match printer.state.as_deref() {
        Some(p) if !p.is_empty() => p.to_string(),
        // OctoPrint is up but has no printer on its serial port.
        _ if job.state.is_empty() => "Offline".to_string(),
        _ => job.state.clone(),
    });
    live.busy = job.busy();
    live.paused = job.paused();
    if job.path.is_some() {
        live.job = Some(job.name());
    }
    live.progress = job.busy().then(|| job.completion.map(percent)).flatten();
    live.trays = trays;
    let mut telemetry = printer.telemetry.clone();
    if job.busy() {
        telemetry.elapsed_s = job.print_time;
        telemetry.remaining_s = job.print_time_left;
    }
    live.telemetry = telemetry;
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    /// Every state OctoPrint has for a print under way shows as one, and
    /// pausing shows as paused.
    #[test]
    fn busy_and_paused_from_the_job_state() {
        let live_of = |state: &str| {
            let job = Job::from_json(&json!({
                "job": {"file": {"path": "a.gcode"}},
                "progress": {"completion": 40.0},
                "state": state
            }));
            let mut l = Live::default();
            live(&mut l, &job, &PrinterReport::default(), vec![]);
            (l.busy, l.paused)
        };
        assert_eq!(live_of("Printing from SD"), (true, false));
        assert_eq!(live_of("Pausing"), (true, true));
        assert_eq!(live_of("Paused"), (true, true));
        assert_eq!(live_of("Resuming"), (true, false));
        assert_eq!(live_of("Cancelling"), (true, false));
        assert_eq!(live_of("Operational"), (false, false));
    }

    #[test]
    fn reads_the_job() {
        // As in OctoPrint's API documentation.
        let j = Job::from_json(&json!({
            "job": {
                "file": {"name": "whistle_v2.gcode", "origin": "local", "size": 1468987,
                         "date": 1378847754, "path": "parts/whistle_v2.gcode"},
                "estimatedPrintTime": 8811,
                "filament": {"tool0": {"length": 810, "volume": 5.36}, "tool1": {"length": 0, "volume": 0}}
            },
            "progress": {"completion": 22.98468264184775, "filepos": 337942,
                         "printTime": 276, "printTimeLeft": 912},
            "state": "Printing"
        }));
        assert!(j.busy() && !j.failed());
        assert_eq!(j.name(), "whistle_v2");
        assert_eq!(j.path.as_deref(), Some("parts/whistle_v2.gcode"));
        assert_eq!(j.completion.map(percent), Some(23));
        assert_eq!(
            j.filament,
            vec![ToolUse {
                tool: 0,
                length_mm: 810.0,
                volume_cm3: 5.36
            }]
        );

        // Nothing selected, and an old version's single tool.
        let idle = Job::from_json(&json!({
            "job": {"file": {"name": null, "path": null}, "filament": null},
            "progress": {"completion": null}, "state": "Operational"
        }));
        assert!(!idle.busy());
        assert!(idle.filament.is_empty());
        let old = Job::from_json(&json!({
            "job": {"file": {"name": "a.gco"}, "filament": {"length": 1200.5}},
            "progress": {"completion": 100.0}, "state": "Operational"
        }));
        assert_eq!(old.name(), "a");
        assert_eq!(old.filament[0].tool, 0);
        assert_eq!(old.filament[0].volume_cm3, 0.0);
        assert!(
            Job::from_json(
                &json!({"state": "Offline after error", "job": {"file": {"path": "a.g"}}})
            )
            .failed()
        );
        assert!(
            Job::from_json(&json!({"state": "Printing from SD", "job": {"file": {"path": "a.g"}}}))
                .busy()
        );
    }

    #[test]
    fn printer_report_temperatures() {
        let r = PrinterReport::from_json(&json!({
            "state": {"text": "Printing"},
            "temperature": {
                "tool0": {"actual": 205.1, "target": 205},
                "bed": {"actual": 60, "target": 60},
                "chamber": {"actual": null, "target": null}
            }
        }));
        assert_eq!(r.state.as_deref(), Some("Printing"));
        assert_eq!(r.telemetry.nozzles, [Heater::new(205.1, Some(205.0))]);
        assert_eq!(r.telemetry.bed, Some(Heater::new(60.0, Some(60.0))));
        assert_eq!(r.telemetry.chamber, None);
    }

    #[test]
    fn job_times_while_printing() {
        let json = |state: &str| {
            json!({
                "job": {"file": {"path": "a.gcode"}},
                "progress": {"completion": 5.0, "printTime": 300, "printTimeLeft": 6000},
                "state": state
            })
        };
        let mut l = Live::default();
        let printer = PrinterReport::default();
        live(&mut l, &Job::from_json(&json("Printing")), &printer, vec![]);
        assert_eq!(l.telemetry.elapsed_s, Some(300));
        assert_eq!(l.telemetry.remaining_s, Some(6000));
        live(
            &mut l,
            &Job::from_json(&json("Operational")),
            &printer,
            vec![],
        );
        assert_eq!(l.telemetry.elapsed_s, None);
        assert_eq!(l.telemetry.remaining_s, None);
    }

    #[test]
    fn no_printer_on_port() {
        let mut l = Live::default();
        live(&mut l, &Job::default(), &PrinterReport::default(), vec![]);
        assert_eq!(l.print_state.as_deref(), Some("Offline"));
        assert_eq!(l.telemetry, Telemetry::default());
    }

    #[test]
    fn grams_from_volume_or_length() {
        let both = ToolUse {
            tool: 0,
            length_mm: 810.0,
            volume_cm3: 5.36,
        };
        // 5.36 cm³ of PLA at 1.24 g/cm³.
        assert_eq!(grams(&both, dec!(1.75), Some(dec!(1.24))), Some(dec!(6.65)));
        // Only a length: 1 m of 1.75 mm filament is 2.405 cm³.
        let length = ToolUse {
            tool: 0,
            length_mm: 1000.0,
            volume_cm3: 0.0,
        };
        assert_eq!(
            grams(&length, dec!(1.75), Some(dec!(1.24))),
            Some(dec!(2.98))
        );
        assert_eq!(
            grams(&length, dec!(2.85), Some(dec!(1.24))),
            Some(dec!(7.91))
        );
        // No density, no grams: the print waits for them instead.
        assert_eq!(grams(&both, dec!(1.75), None), None);
    }
}
