//! `GET /metrics`, in the Prometheus text format, written by hand: there
//! are few enough numbers that a metrics library would be most of the code.
//!
//! It's off unless `METRICS_TOKEN` is set, and then asks for that token as
//! `Authorization: Bearer ...`: the numbers describe the inventory, which
//! nobody should read without signing in. Counters live in this process and
//! start at zero when it starts; the inventory numbers are read from the
//! database on each scrape.

use crate::AppState;
use axum::{
    extract::{MatchedPath, Request},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    sync::{Mutex, OnceLock, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The upper bounds of the request time buckets, in seconds.
const BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

#[derive(Default, Clone)]
struct Times {
    /// How many took up to each of `BUCKETS`.
    buckets: [u64; 11],
    count: u64,
    sum: f64,
}

#[derive(Default, Clone, Copy)]
struct Task {
    ok: u64,
    failed: u64,
    last_run: f64,
    last_ok: f64,
}

#[derive(Default)]
struct Registry {
    /// By method, route and status.
    requests: BTreeMap<(String, String, u16), u64>,
    /// By method and route.
    times: BTreeMap<(String, String), Times>,
    /// By the kind of channel and whether it took the message.
    notifications: BTreeMap<(String, bool), u64>,
    tasks: BTreeMap<&'static str, Task>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

fn started() -> f64 {
    static STARTED: OnceLock<f64> = OnceLock::new();
    *STARTED.get_or_init(unix_now)
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or_default()
}

static TOKEN: RwLock<Option<String>> = RwLock::new(None);

/// Turns `/metrics` on with the token that reads it (`METRICS_TOKEN`), or
/// off with None.
pub fn set_token(token: Option<String>) {
    started();
    if let Ok(mut t) = TOKEN.write() {
        *t = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
    }
}

/// A notification went to a channel of `kind`, or didn't.
pub fn notification(kind: &str, ok: bool) {
    if let Ok(mut r) = registry().lock() {
        *r.notifications.entry((kind.to_string(), ok)).or_default() += 1;
    }
}

/// A background job finished a round: `notifications` (the regular check),
/// `backup` (an automatic backup), `update_check`, `mqtt` (a connection to
/// the broker ended), `exchange_rates` (the daily fetch).
pub fn task(name: &'static str, ok: bool) {
    if let Ok(mut r) = registry().lock() {
        let t = r.tasks.entry(name).or_default();
        t.last_run = unix_now();
        if ok {
            t.ok += 1;
            t.last_ok = t.last_run;
        } else {
            t.failed += 1;
        }
    }
}

fn observe(method: &str, route: &str, status: u16, took: Duration) {
    let Ok(mut r) = registry().lock() else {
        return;
    };
    *r.requests
        .entry((method.to_string(), route.to_string(), status))
        .or_default() += 1;
    let t = r
        .times
        .entry((method.to_string(), route.to_string()))
        .or_default();
    let secs = took.as_secs_f64();
    for (i, le) in BUCKETS.iter().enumerate() {
        if secs <= *le {
            t.buckets[i] += 1;
        }
    }
    t.count += 1;
    t.sum += secs;
}

/// Middleware for the API: counts each request and how long it took, by
/// the route's pattern (`/api/spools/{id}`), never the address itself, so
/// ids and tokens in addresses don't become labels.
pub async fn track(req: Request, next: Next) -> Response {
    let method = req.method().as_str().to_string();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "unmatched".to_string());
    let began = Instant::now();
    let res = next.run(req).await;
    observe(&method, &route, res.status().as_u16(), began.elapsed());
    res
}

/// A label's value, escaped.
fn esc(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn head(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
}

fn same(a: &str, b: &str) -> bool {
    use sha2::{Digest, Sha256};
    // Compared as digests, so the time taken says nothing about the token.
    Sha256::digest(a.as_bytes()) == Sha256::digest(b.as_bytes())
}

/// `GET /metrics`.
pub async fn serve(state: &AppState, headers: &HeaderMap) -> Response {
    let Some(token) = TOKEN.read().ok().and_then(|t| t.clone()) else {
        return (
            StatusCode::NOT_FOUND,
            "Metrics are off. Set METRICS_TOKEN to turn them on.\n",
        )
            .into_response();
    };
    let sent = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim);
    if !sent.is_some_and(|s| same(s, &token)) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "Send the metrics token as Authorization: Bearer ...\n",
        )
            .into_response();
    }
    match render(state).await {
        Ok(text) => (
            [
                (
                    header::CONTENT_TYPE,
                    "text/plain; version=0.0.4; charset=utf-8",
                ),
                (header::CACHE_CONTROL, "no-store"),
            ],
            text,
        )
            .into_response(),
        Err(e) => {
            tracing::warn!("metrics: {e}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "The database can't be read.\n",
            )
                .into_response()
        }
    }
}

/// Everything, as text.
pub async fn render(state: &AppState) -> crate::error::AppResult<String> {
    use crate::repo::metrics as db;
    let pool = &state.pool;
    let mut out = String::with_capacity(8 * 1024);

    head(
        &mut out,
        "rollcall_build_info",
        "gauge",
        "This build: always 1.",
    );
    let _ = writeln!(
        out,
        "rollcall_build_info{{version=\"{}\",commit=\"{}\",branch=\"{}\",database=\"{}\"}} 1",
        env!("CARGO_PKG_VERSION"),
        esc(crate::update::commit().unwrap_or("")),
        esc(crate::update::branch().unwrap_or("")),
        match pool.backend() {
            crate::db::Backend::Postgres => "postgres",
            crate::db::Backend::Sqlite => "sqlite",
            crate::db::Backend::MySql => "mysql",
        }
    );
    head(
        &mut out,
        "rollcall_start_time_seconds",
        "gauge",
        "When this server started, in Unix time.",
    );
    let _ = writeln!(out, "rollcall_start_time_seconds {}", started());

    // The inventory, across every account.
    let groups = db::spools(pool).await?;
    head(
        &mut out,
        "rollcall_spools",
        "gauge",
        "Spool entries, by status and material.",
    );
    for g in &groups {
        let _ = writeln!(
            out,
            "rollcall_spools{{status=\"{}\",material=\"{}\"}} {}",
            esc(&g.status),
            esc(&g.material),
            g.spools
        );
    }
    head(
        &mut out,
        "rollcall_filament_grams",
        "gauge",
        "Grams of filament left, by status and material.",
    );
    for g in &groups {
        let _ = writeln!(
            out,
            "rollcall_filament_grams{{status=\"{}\",material=\"{}\"}} {}",
            esc(&g.status),
            esc(&g.material),
            g.grams.normalize()
        );
    }
    head(
        &mut out,
        "rollcall_low_stock_spools",
        "gauge",
        "Spools under their account's low-stock amount.",
    );
    let _ = writeln!(
        out,
        "rollcall_low_stock_spools {}",
        groups.iter().map(|g| g.low).sum::<i64>()
    );
    head(&mut out, "rollcall_accounts", "gauge", "Accounts.");
    let _ = writeln!(out, "rollcall_accounts {}", db::accounts(pool).await?);

    // Prints.
    let prints = db::prints(pool).await?;
    head(
        &mut out,
        "rollcall_prints",
        "gauge",
        "Prints logged, by how they went (success or failed).",
    );
    for p in &prints {
        let _ = writeln!(
            out,
            "rollcall_prints{{result=\"{}\"}} {}",
            esc(&p.outcome),
            p.prints
        );
    }
    head(
        &mut out,
        "rollcall_print_grams",
        "gauge",
        "Grams of filament the logged prints took, by how they went.",
    );
    for p in &prints {
        let _ = writeln!(
            out,
            "rollcall_print_grams{{result=\"{}\"}} {}",
            esc(&p.outcome),
            p.grams.normalize()
        );
    }
    head(
        &mut out,
        "rollcall_prints_waiting",
        "gauge",
        "Prints that wait for a spool to be picked or their grams entered.",
    );
    let _ = writeln!(
        out,
        "rollcall_prints_waiting {}",
        db::prints_waiting(pool).await?
    );

    // Printer connections.
    let printers = db::printers(pool).await?;
    head(
        &mut out,
        "rollcall_printer_state",
        "gauge",
        "Each connected printer's link: 1 for the state it's in (off, connecting, online, offline).",
    );
    let mut progress = Vec::new();
    for (id, name, kind, enabled) in &printers {
        let live = state.printers.live(*id).await;
        let now = match live.state {
            _ if !enabled => "off",
            crate::models::LinkState::Off => "off",
            crate::models::LinkState::Connecting => "connecting",
            crate::models::LinkState::Online => "online",
            crate::models::LinkState::Offline => "offline",
        };
        for s in ["off", "connecting", "online", "offline"] {
            let _ = writeln!(
                out,
                "rollcall_printer_state{{printer=\"{}\",kind=\"{}\",state=\"{s}\"}} {}",
                esc(name),
                esc(kind),
                u8::from(s == now)
            );
        }
        if let Some(p) = live.progress {
            progress.push((name, kind, p));
        }
    }
    head(
        &mut out,
        "rollcall_printer_progress_percent",
        "gauge",
        "How far a printer's print is, while it prints.",
    );
    for (name, kind, p) in progress {
        let _ = writeln!(
            out,
            "rollcall_printer_progress_percent{{printer=\"{}\",kind=\"{}\"}} {p}",
            esc(name),
            esc(kind)
        );
    }

    // The Home Assistant MQTT link.
    head(
        &mut out,
        "rollcall_mqtt_connected",
        "gauge",
        "1 while connected to the MQTT broker for Home Assistant.",
    );
    let _ = writeln!(
        out,
        "rollcall_mqtt_connected {}",
        u8::from(state.notify.mqtt_status() == "connected")
    );

    // The database's connections.
    let (open, idle, max) = pool.pool_stats();
    head(
        &mut out,
        "rollcall_db_pool_connections",
        "gauge",
        "Database connections open, by whether one is in use.",
    );
    let idle = u32::try_from(idle).unwrap_or(u32::MAX).min(open);
    let _ = writeln!(
        out,
        "rollcall_db_pool_connections{{state=\"idle\"}} {idle}\n\
         rollcall_db_pool_connections{{state=\"in_use\"}} {}",
        open - idle
    );
    head(
        &mut out,
        "rollcall_db_pool_max_connections",
        "gauge",
        "The most database connections opened at once.",
    );
    let _ = writeln!(out, "rollcall_db_pool_max_connections {max}");

    // What this process counted since it started.
    let (requests, times, notifications, tasks) = {
        let r = registry()
            .lock()
            .map_err(|_| anyhow::anyhow!("the metrics are locked"))?;
        (
            r.requests.clone(),
            r.times.clone(),
            r.notifications.clone(),
            r.tasks.clone(),
        )
    };
    head(
        &mut out,
        "rollcall_notifications_total",
        "counter",
        "Notifications sent, by kind of channel and whether it took them.",
    );
    for ((kind, ok), n) in &notifications {
        let _ = writeln!(
            out,
            "rollcall_notifications_total{{channel=\"{}\",result=\"{}\"}} {n}",
            esc(kind),
            if *ok { "delivered" } else { "failed" }
        );
    }
    head(
        &mut out,
        "rollcall_task_runs_total",
        "counter",
        "Rounds a background job finished, by how they went.",
    );
    for (name, t) in &tasks {
        let _ = writeln!(
            out,
            "rollcall_task_runs_total{{task=\"{name}\",result=\"ok\"}} {}\n\
             rollcall_task_runs_total{{task=\"{name}\",result=\"failed\"}} {}",
            t.ok, t.failed
        );
    }
    head(
        &mut out,
        "rollcall_task_last_run_timestamp_seconds",
        "gauge",
        "When a background job last finished a round, in Unix time.",
    );
    for (name, t) in &tasks {
        let _ = writeln!(
            out,
            "rollcall_task_last_run_timestamp_seconds{{task=\"{name}\"}} {}",
            t.last_run
        );
    }
    head(
        &mut out,
        "rollcall_task_last_success_timestamp_seconds",
        "gauge",
        "When a background job last finished a round without an error, in Unix time; 0 if never.",
    );
    for (name, t) in &tasks {
        let _ = writeln!(
            out,
            "rollcall_task_last_success_timestamp_seconds{{task=\"{name}\"}} {}",
            t.last_ok
        );
    }
    head(
        &mut out,
        "rollcall_http_requests_total",
        "counter",
        "API requests, by method, route pattern and status.",
    );
    for ((method, route, status), n) in &requests {
        let _ = writeln!(
            out,
            "rollcall_http_requests_total{{method=\"{}\",route=\"{}\",status=\"{status}\"}} {n}",
            esc(method),
            esc(route)
        );
    }
    head(
        &mut out,
        "rollcall_http_request_duration_seconds",
        "histogram",
        "How long API requests took, by method and route pattern.",
    );
    for ((method, route), t) in &times {
        let labels = format!("method=\"{}\",route=\"{}\"", esc(method), esc(route));
        for (i, le) in BUCKETS.iter().enumerate() {
            let _ = writeln!(
                out,
                "rollcall_http_request_duration_seconds_bucket{{{labels},le=\"{le}\"}} {}",
                t.buckets[i]
            );
        }
        let _ = writeln!(
            out,
            "rollcall_http_request_duration_seconds_bucket{{{labels},le=\"+Inf\"}} {}\n\
             rollcall_http_request_duration_seconds_sum{{{labels}}} {}\n\
             rollcall_http_request_duration_seconds_count{{{labels}}} {}",
            t.count, t.sum, t.count
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_counted_into_buckets() {
        observe("GET", "/test/buckets", 200, Duration::from_millis(30));
        observe("GET", "/test/buckets", 200, Duration::from_secs(20));
        let r = registry().lock().unwrap();
        let t = &r.times[&("GET".to_string(), "/test/buckets".to_string())];
        assert_eq!(t.count, 2);
        // 30 ms is in every bucket from 0.05 s up; 20 s only in +Inf.
        assert_eq!(t.buckets[2], 0);
        assert_eq!(t.buckets[3], 1);
        assert_eq!(t.buckets[10], 1);
        assert_eq!(
            r.requests[&("GET".to_string(), "/test/buckets".to_string(), 200)],
            2
        );
    }

    #[test]
    fn labels_are_escaped() {
        assert_eq!(esc("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
        assert!(same("token", "token"));
        assert!(!same("token", "tokem"));
    }
}
