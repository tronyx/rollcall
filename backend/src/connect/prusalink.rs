//! Prusa printers, through PrusaLink's HTTP API (`/api/v1`): the MK4, MK3.9,
//! CORE One, XL and MINI with PrusaLink on, and the MK3 with a Raspberry Pi.
//! The job says how far the print got, and the print file's metadata has
//! the slicer's grams per tool.

use super::{
    dial::Dial,
    http::{self, Error, Http},
};
use crate::{
    gcode::{SlicedPrint, SlotUsage, hex_color, split_values},
    models::{Heater, Live, Telemetry, Tray},
};
use md5::{Digest, Md5};
use rust_decimal::{Decimal, prelude::FromPrimitive};
use serde_json::Value;
use std::{
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The user name PrusaLink sets on the printers that come with it.
pub const DEFAULT_USER: &str = "maker";

/// Where Rollcall finds PrusaLink.
#[derive(Debug, Clone)]
pub struct Target {
    /// `http://host`, with no trailing slash.
    pub base: String,
    /// With a user name, Rollcall signs in with HTTP Digest; without one,
    /// the secret is an API key.
    pub username: Option<String>,
    pub secret: Option<String>,
    pub every: Duration,
    /// How its connections are opened: from Rollcall, as far as the
    /// printer's owner may connect, or through a connector.
    pub dial: Dial,
}

/// What the printer is doing now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// `IDLE`, `BUSY`, `PRINTING`, `PAUSED`, `FINISHED`, `STOPPED`,
    /// `ERROR`, `ATTENTION` or `READY`.
    pub state: String,
    pub job_id: Option<i64>,
    pub progress: Option<f64>,
    /// Temperatures, speed and the job's times. The times are only set
    /// while a print is under way.
    pub telemetry: Telemetry,
}

/// A finite number.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|f| f.is_finite())
}

/// Whole seconds from a finite, non-negative number.
fn seconds(v: &Value) -> Option<i64> {
    number(v).filter(|f| *f >= 0.0).map(|f| f.round() as i64)
}

impl Status {
    /// What `/api/v1/status` says.
    pub fn from_json(v: &Value) -> Self {
        let printer = &v["printer"];
        let heater = |temp: &str, target: &str| {
            Some(Heater::new(
                number(&printer[temp])?,
                number(&printer[target]),
            ))
        };
        let mut status = Self {
            state: printer["state"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_uppercase(),
            job_id: v["job"]["id"].as_i64(),
            progress: v["job"]["progress"].as_f64(),
            telemetry: Telemetry {
                nozzles: heater("temp_nozzle", "target_nozzle").into_iter().collect(),
                bed: heater("temp_bed", "target_bed"),
                speed: number(&printer["speed"])
                    .filter(|f| *f >= 0.0)
                    .map(|f| format!("{}%", f.round() as i64)),
                ..Telemetry::default()
            },
        };
        if status.busy() {
            status.telemetry.elapsed_s = seconds(&v["job"]["time_printing"]);
            status.telemetry.remaining_s = seconds(&v["job"]["time_remaining"]);
        }
        status
    }

    /// A print is under way, even if it's waiting on the person.
    pub fn busy(&self) -> bool {
        matches!(
            self.state.as_str(),
            "PRINTING" | "PAUSED" | "ATTENTION" | "BUSY"
        ) && self.job_id.is_some()
    }

    /// The print is under way but paused, or waiting on the person.
    pub fn paused(&self) -> bool {
        self.busy() && matches!(self.state.as_str(), "PAUSED" | "ATTENTION")
    }
}

/// The job the printer is on, or just ended.
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub id: i64,
    /// `PRINTING`, `PAUSED`, `FINISHED`, `STOPPED` or `ERROR`.
    pub state: String,
    pub progress: f64,
    /// The print's name, without the extension.
    pub name: String,
    /// Where to download the file, like `/api/files/local/a.gcode/raw` or
    /// `/usb/BENCHY~1.BGC`.
    pub download: Option<String>,
    pub meta: Value,
}

impl Job {
    fn from_json(v: &Value) -> Option<Self> {
        let file = &v["file"];
        let display = file["display_name"]
            .as_str()
            .or_else(|| file["name"].as_str())
            .unwrap_or_default();
        let name = [".bgcode", ".gcode", ".bgc", ".gco", ".g"]
            .iter()
            .find_map(|ext| {
                display
                    .len()
                    .checked_sub(ext.len())
                    .filter(|&i| display.is_char_boundary(i))
                    .filter(|&i| display[i..].eq_ignore_ascii_case(ext))
                    .map(|i| &display[..i])
            })
            .unwrap_or(display);
        Some(Self {
            id: v["id"].as_i64()?,
            state: v["state"].as_str().unwrap_or_default().to_string(),
            progress: v["progress"].as_f64().unwrap_or(0.0),
            name: name.to_string(),
            download: file["refs"]["download"]
                .as_str()
                .map(str::to_string)
                .or_else(|| {
                    // Older PrusaLink: the file's own path.
                    let (path, name) = (file["path"].as_str()?, file["name"].as_str()?);
                    Some(format!("/api/v1/files{path}/{name}"))
                }),
            meta: file["meta"].clone(),
        })
    }

    /// A key for the job that stays the same while it runs.
    pub fn key(&self) -> String {
        format!("prusalink:{}:{}", self.id, self.name)
    }
}

/// The percent a job got to, from PrusaLink's progress.
pub fn percent(progress: f64) -> u8 {
    progress.round().clamp(0.0, 100.0) as u8
}

/// The grams per tool from the file's metadata, which PrusaLink reads out
/// of the G-code. Slicer filament N runs on tool T(N-1).
pub fn sliced_from_meta(m: &Value) -> Option<SlicedPrint> {
    let per_tool = m
        .get("filament used [g] per tool")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty());
    let weights: Vec<f64> = match per_tool {
        Some(a) => a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect(),
        None => vec![m.get("filament used [g]")?.as_f64()?],
    };
    let types = match m.get("filament_type") {
        Some(Value::String(s)) => split_values(s),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .collect(),
        _ => Vec::new(),
    };
    let colors: Vec<String> = match m
        .get("extruder_colour")
        .or_else(|| m.get("filament_colour"))
    {
        Some(Value::String(s)) => split_values(s),
        _ => Vec::new(),
    };
    let slots: Vec<SlotUsage> = weights
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let grams = Decimal::from_f64(*g)?.round_dp(2);
            (grams > Decimal::ZERO).then(|| SlotUsage {
                slot: i as i16 + 1,
                grams,
                profile: None,
                filament_type: types
                    .get(i)
                    .or(types.first().filter(|_| types.len() == 1))
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty()),
                color_hex: colors.get(i).and_then(|c| hex_color(c)),
            })
        })
        .collect();
    (!slots.is_empty()).then_some(SlicedPrint {
        slicer: None,
        printer: m
            .get("printer_model")
            .and_then(Value::as_str)
            .map(str::to_string),
        slots,
        ..Default::default()
    })
}

/// A Digest challenge from the printer, kept for the next requests.
#[derive(Debug, Clone, Default)]
struct Challenge {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    qop: bool,
    sess: bool,
    count: u32,
}

impl Challenge {
    fn parse(header: &str) -> Option<Self> {
        let rest = header.trim().strip_prefix("Digest")?.trim();
        let mut c = Challenge::default();
        for part in split_params(rest) {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let v = v.trim().trim_matches('"').to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "realm" => c.realm = v,
                "nonce" => c.nonce = v,
                "opaque" => c.opaque = Some(v),
                "qop" => c.qop = v.split(',').any(|q| q.trim() == "auth"),
                "algorithm" => c.sess = v.eq_ignore_ascii_case("MD5-sess"),
                _ => {}
            }
        }
        (!c.nonce.is_empty()).then_some(c)
    }

    fn header(&mut self, user: &str, pass: &str, uri: &str) -> String {
        self.count += 1;
        let nc = format!("{:08x}", self.count);
        let cnonce = format!(
            "{:016x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64)
                ^ u64::from(self.count)
        );
        let mut ha1 = md5_hex(&format!("{user}:{}:{pass}", self.realm));
        if self.sess {
            ha1 = md5_hex(&format!("{ha1}:{}:{cnonce}", self.nonce));
        }
        let ha2 = md5_hex(&format!("GET:{uri}"));
        let response = if self.qop {
            md5_hex(&format!("{ha1}:{}:{nc}:{cnonce}:auth:{ha2}", self.nonce))
        } else {
            md5_hex(&format!("{ha1}:{}:{ha2}", self.nonce))
        };
        let mut h = format!(
            "Digest username=\"{user}\", realm=\"{}\", nonce=\"{}\", uri=\"{uri}\", \
             response=\"{response}\", algorithm={}",
            self.realm,
            self.nonce,
            if self.sess { "MD5-sess" } else { "MD5" }
        );
        if self.qop {
            h.push_str(&format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""));
        }
        if let Some(o) = &self.opaque {
            h.push_str(&format!(", opaque=\"{o}\""));
        }
        h
    }
}

/// `a="x, y", b=z` into its parameters, keeping commas inside quotes.
fn split_params(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn md5_hex(s: &str) -> String {
    Md5::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Talks to one PrusaLink.
pub struct Client {
    http: Http,
    target: Target,
    challenge: Mutex<Option<Challenge>>,
}

impl Client {
    /// Asks the way `target.dial` says: directly, with a client made for
    /// how far the printer's owner may connect (see `http::client_within`),
    /// or through a connector.
    pub fn new(target: Target) -> Self {
        Self {
            http: Http::through(&target.dial, &target.base),
            target,
            challenge: Mutex::new(None),
        }
    }

    /// How often the printer is asked; also the wait before trying again.
    pub fn every(&self) -> std::time::Duration {
        self.target.every
    }

    /// One GET, with the sign-in the printer last asked for or the key.
    async fn request(&self, path: &str) -> Result<reqwest::Response, Error> {
        let header = match (&self.target.username, &self.target.secret) {
            (Some(user), pass) => {
                let mut challenge = self.challenge.lock().unwrap();
                let pass = pass.as_deref().unwrap_or_default();
                challenge
                    .as_mut()
                    .map(|c| ("Authorization", c.header(user, pass, path)))
            }
            (None, Some(key)) => Some(("X-Api-Key", key.clone())),
            (None, None) => None,
        };
        let headers: Vec<_> = header.iter().map(|(name, v)| (*name, v.as_str())).collect();
        let url = format!("{}{path}", self.target.base);
        self.http.get(&url, &headers).await
    }

    /// A GET, signing in again when the printer asks.
    async fn get(&self, path: &str) -> Result<reqwest::Response, Error> {
        let res = self.request(path).await?;
        if res.status().as_u16() == 401 && self.target.username.is_some() {
            let challenge = res
                .headers()
                .get_all("www-authenticate")
                .iter()
                .filter_map(|v| v.to_str().ok())
                .find_map(Challenge::parse);
            if let Some(c) = challenge {
                // The first answer's connection is closed before the next
                // is opened.
                drop(res);
                *self.challenge.lock().unwrap() = Some(c);
                return Ok(self.request(path).await?.error_for_status()?);
            }
        }
        Ok(res.error_for_status()?)
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let v = http::json(self.get("/api/v1/status").await?).await?;
        Ok(Status::from_json(&v))
    }

    /// The job the printer is on, or `None` between jobs.
    pub async fn job(&self) -> Result<Option<Job>, Error> {
        let res = self.get("/api/v1/job").await?;
        if res.status().as_u16() == 204 {
            return Ok(None);
        }
        let v = http::json(res).await?;
        Ok(Job::from_json(&v))
    }

    /// How many tools the printer has, as far as PrusaLink says: five with
    /// an MMU, otherwise one (an XL's tools show from its prints).
    pub async fn tools(&self) -> Result<usize, Error> {
        let v = match self.get("/api/v1/info").await {
            Ok(r) => http::json(r).await?,
            Err(Error::Missing) => return Ok(1),
            Err(e) => return Err(e),
        };
        Ok(if v["mmu"].as_bool() == Some(true) {
            5
        } else {
            1
        })
    }

    /// Reads the grams from the print file itself. `path` is the printer's
    /// word for where the file is: only a path on the printer itself is
    /// asked for.
    pub async fn download(&self, path: &str) -> Result<Option<SlicedPrint>, Error> {
        if !path.starts_with('/') {
            return Err(Error::Other(
                "the printer gave a file address that isn't a path on it".into(),
            ));
        }
        http::read_print(self.get(path).await?).await
    }
}

/// Fills in what the person sees about the printer.
pub fn live(live: &mut Live, status: &Status, job: Option<&Job>, trays: Vec<Tray>) {
    live.print_state = Some(status.state.clone()).filter(|s| !s.is_empty());
    live.busy = status.busy();
    live.paused = status.paused();
    if let Some(j) = job {
        live.job = Some(j.name.clone());
    }
    live.progress = status
        .busy()
        .then_some(status.progress)
        .flatten()
        .map(percent);
    live.trays = trays;
    live.telemetry = status.telemetry.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A print waiting on the person shows as under way and paused; the
    /// printer busy with a job shows as under way.
    #[test]
    fn busy_and_paused_from_the_status() {
        let live_of = |v: Value| {
            let mut l = Live::default();
            live(&mut l, &Status::from_json(&v), None, Vec::new());
            (l.busy, l.paused)
        };
        let job = |state: &str| json!({"printer": {"state": state}, "job": {"id": 3}});
        assert_eq!(live_of(job("ATTENTION")), (true, true));
        assert_eq!(live_of(job("PAUSED")), (true, true));
        assert_eq!(live_of(job("BUSY")), (true, false));
        assert_eq!(live_of(job("PRINTING")), (true, false));
        assert_eq!(
            live_of(json!({"printer": {"state": "BUSY"}})),
            (false, false)
        );
        assert_eq!(
            live_of(json!({"printer": {"state": "IDLE"}})),
            (false, false)
        );
    }

    #[test]
    fn jobs_and_their_grams() {
        let j = Job::from_json(&json!({
            "id": 42, "state": "STOPPED", "progress": 37.6,
            "file": {"name": "BENCHY~1.BGC", "display_name": "Benchy_PETG.bgcode",
                "path": "/usb", "refs": {"download": "/usb/BENCHY~1.BGC"},
                "meta": {"filament used [g] per tool": [0.0, 12.346],
                    "filament_type": "PLA;PETG", "extruder_colour": "#FF0000;#00FF00",
                    "printer_model": "MK4S"}}
        }))
        .unwrap();
        assert_eq!(j.name, "Benchy_PETG");
        assert_eq!(j.key(), "prusalink:42:Benchy_PETG");
        assert_eq!(j.download.as_deref(), Some("/usb/BENCHY~1.BGC"));
        assert_eq!(percent(j.progress), 38);
        let p = sliced_from_meta(&j.meta).unwrap();
        assert_eq!(p.slots.len(), 1);
        assert_eq!(p.slots[0].slot, 2);
        assert_eq!(p.slots[0].grams, Decimal::new(1235, 2));
        assert_eq!(p.slots[0].filament_type.as_deref(), Some("PETG"));
        assert_eq!(p.slots[0].color_hex.as_deref(), Some("#00FF00"));
        assert_eq!(p.printer.as_deref(), Some("MK4S"));

        let one =
            sliced_from_meta(&json!({"filament used [g]": 9.5, "filament_type": "PLA"})).unwrap();
        assert_eq!(one.slots[0].slot, 1);
        assert_eq!(one.slots[0].filament_type.as_deref(), Some("PLA"));
        assert!(sliced_from_meta(&json!({"filament_type": "PLA"})).is_none());
    }

    #[test]
    fn status_temperatures_and_times() {
        let s = Status::from_json(&json!({
            "printer": {"state": "PRINTING", "temp_nozzle": 215.2, "target_nozzle": 215,
                "temp_bed": 60.1, "target_bed": 60, "speed": 100},
            "job": {"id": 3, "progress": 12.0, "time_printing": 420, "time_remaining": 3000}
        }));
        let t = &s.telemetry;
        assert_eq!(t.nozzles, [Heater::new(215.2, Some(215.0))]);
        assert_eq!(t.bed, Some(Heater::new(60.1, Some(60.0))));
        assert_eq!(t.speed.as_deref(), Some("100%"));
        assert_eq!(t.elapsed_s, Some(420));
        assert_eq!(t.remaining_s, Some(3000));
        let mut l = Live::default();
        live(&mut l, &s, None, Vec::new());
        assert_eq!(l.telemetry, s.telemetry);

        let idle = Status::from_json(&json!({"printer": {"state": "IDLE", "temp_nozzle": 24}}));
        assert_eq!(idle.telemetry.nozzles, [Heater::new(24.0, None)]);
        assert_eq!(idle.telemetry.bed, None);
        assert_eq!(idle.telemetry.elapsed_s, None);
        assert_eq!(idle.telemetry.remaining_s, None);

        // Times of a finished job are not shown; bad numbers are dropped.
        let done = Status::from_json(&json!({
            "printer": {"state": "FINISHED", "temp_nozzle": null, "temp_bed": -5.5, "speed": -1},
            "job": {"id": 3, "time_printing": 900, "time_remaining": -1}
        }));
        assert!(done.telemetry.nozzles.is_empty());
        assert_eq!(done.telemetry.speed, None);
        assert_eq!(done.telemetry.elapsed_s, None);
    }

    #[test]
    fn digest_answers() {
        // RFC 2617's example, section 3.5.
        let mut c = Challenge::parse(
            r#"Digest realm="testrealm@host.com", qop="auth,auth-int",
               nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#,
        )
        .unwrap();
        assert!(c.qop && !c.sess);
        // Without qop the answer doesn't depend on the client nonce.
        c.qop = false;
        let h = c.header("Mufasa", "Circle Of Life", "/dir/index.html");
        assert!(
            h.contains(r#"response="670fd8c2df070c60b045671b8b24ff02""#),
            "{h}"
        );
        assert!(h.contains(r#"opaque="5ccc069c403ebaf9f0171e9517f40e41""#));
        assert!(Challenge::parse("Basic realm=x").is_none());
    }
}
