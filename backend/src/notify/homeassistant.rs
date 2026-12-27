//! Home Assistant sensors over MQTT, with MQTT discovery: each account is a
//! device with its spool count, kilograms left, low spools, prints waiting
//! for a spool and spools due for drying, plus a sensor for each open spool
//! and a few for each dryer: whether it's drying, the spools in it, the
//! temperature, when the dry started and ends, and the minutes left.
//!
//! The connection can be TLS (`mqtt_tls`). Rollcall says it's `online` on
//! `rollcall/status`, which every sensor names as its availability topic,
//! and leaves `offline` there as its last will, so the sensors show as
//! unavailable instead of holding their last value when Rollcall or the
//! link is down. Discovery is published again on every connection.
//!
//! The same connection listens to the topics accounts have set up for
//! humidity sensors and scales (`ingest`).

use super::{Notifier, ingest};
use crate::{
    connect::mqtt::{Client, Packet, Will},
    db::q,
    events::{Change, Events},
    models::{PrintFilter, SpoolFilter, SpoolStatus, SpoolView},
    repo::{dryers, mqtt_inputs, notifications, prints, spools, stats},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::broadcast::{Receiver, error::RecvError},
    time::Instant,
};
use uuid::Uuid;

const REFRESH: Duration = Duration::from_secs(5 * 60);
/// How often the dryers' minutes left are published while a timed dry runs.
const TICK: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_secs(30);
/// Where Rollcall says whether it's there: `online`, or `offline` (also
/// its last will).
pub const STATUS_TOPIC: &str = "rollcall/status";

/// A connection to the broker, plain or TLS.
pub trait Io: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Io for T {}

/// The port a broker listens on unless told: 8883 over TLS, else 1883.
pub fn default_port(tls: &str) -> u16 {
    if tls == "off" { 1883 } else { 8883 }
}

/// How the broker's certificate is checked: against `ca` when one is
/// given, else the usual authorities; `insecure` checks nothing.
fn tls_config(mode: &str, ca: Option<&str>) -> io::Result<Arc<rustls::ClientConfig>> {
    if mode == "insecure" {
        return Ok(crate::connect::tls::printer_config());
    }
    let mut roots = rustls::RootCertStore::empty();
    match ca.map(str::trim).filter(|c| !c.is_empty()) {
        Some(pem) => {
            for cert in notifications::pem_certs(pem).map_err(io::Error::other)? {
                roots.add(cert).map_err(|e| {
                    io::Error::other(format!("the broker's CA certificate can't be used: {e}"))
                })?;
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let config =
        rustls::ClientConfig::builder_with_provider(Arc::new(rollcall_link::tls::provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Opens the connection the settings describe. On a hosted Rollcall the
/// broker has to be on the internet: its name is looked up once and the
/// connection goes to the addresses that were checked. One that is refused
/// says only why, since nothing was connected to.
async fn open(host: &str, port: u16, s: &notifications::ServerRow) -> io::Result<Box<dyn Io>> {
    let tcp = tokio::time::timeout(
        Duration::from_secs(10),
        crate::net::Reach::for_settings().tcp_connect(host, port),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "couldn't reach the broker"))?
    .map_err(|e| {
        if crate::net::is_hosted_refusal(&e) {
            io::Error::other(crate::net::HOSTED_ONLY)
        } else {
            e
        }
    })?;
    if s.mqtt_tls == "off" {
        return Ok(Box::new(tcp));
    }
    let config = tls_config(&s.mqtt_tls, s.mqtt_ca.as_deref())?;
    let tls = tokio::time::timeout(
        Duration::from_secs(10),
        crate::connect::tls::wrap(&config, host, tcp),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the broker didn't finish TLS"))?
    .map_err(|e| {
        io::Error::other(format!(
            "TLS to the broker failed ({e}). Check the port, and that its certificate is for \
             this host name and signed by an authority Rollcall knows (or paste its CA)"
        ))
    })?;
    Ok(Box::new(tls))
}

/// Runs until the server shuts down.
pub fn spawn(n: Arc<Notifier>, events: &Events) {
    let mut rx = events.subscribe();
    let events_ = events.clone();
    events.spawn(async move {
        let events = events_;
        // Outlives a connection, so a reconnect doesn't note every
        // sensor's retained reading again.
        let mut kept = ingest::Kept::default();
        loop {
            let settings = match notifications::server(n.pool()).await {
                Ok(s) => s,
                Err(e) => {
                    n.set_mqtt_status(format!("error: {e}"));
                    tokio::time::sleep(RETRY).await;
                    continue;
                }
            };
            let host = settings.mqtt_host.clone().unwrap_or_default();
            if !settings.mqtt_enabled || host.is_empty() {
                n.set_mqtt_status("off");
                n.mqtt_reload.notified().await;
                continue;
            }
            n.set_mqtt_status("connecting");
            let port = settings
                .mqtt_port
                .map_or_else(|| default_port(&settings.mqtt_tls), |p| p as u16);
            let ended = run(&n, &mut rx, &events, &mut kept, &host, port, &settings).await;
            crate::metrics::task("mqtt", ended.is_ok());
            let reload = match ended {
                Ok(()) => true,
                Err(e) => {
                    let why = match e.kind() {
                        io::ErrorKind::PermissionDenied => {
                            "the broker refused the username or password".to_string()
                        }
                        _ => e.to_string(),
                    };
                    tracing::warn!("Home Assistant MQTT: {why}");
                    n.set_mqtt_status(format!("error: {why}"));
                    if why == crate::net::HOSTED_ONLY {
                        // Trying again can't change it: only another
                        // broker in the settings can. Said once, above.
                        n.mqtt_reload.notified().await;
                        continue;
                    }
                    false
                }
            };
            if !reload {
                // Wait, unless the settings change first.
                tokio::select! {
                    _ = tokio::time::sleep(RETRY) => {}
                    _ = n.mqtt_reload.notified() => {}
                }
            }
        }
    });
}

/// Runs until the settings change (Ok) or the connection fails (Err).
async fn run(
    n: &Notifier,
    rx: &mut Receiver<Arc<Change>>,
    events: &Events,
    kept: &mut ingest::Kept,
    host: &str,
    port: u16,
    s: &notifications::ServerRow,
) -> io::Result<()> {
    let stream = open(host, port, s).await?;
    let id = format!("rollcall-{}", &Uuid::new_v4().simple().to_string()[..8]);
    let mut client = tokio::time::timeout(
        Duration::from_secs(15),
        Client::connect_with_will(
            stream,
            &id,
            s.mqtt_username.as_deref().unwrap_or(""),
            s.mqtt_password.as_deref().unwrap_or(""),
            60,
            Some(Will {
                topic: STATUS_TOPIC,
                payload: b"offline",
                retain: true,
            }),
        ),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the broker didn't answer"))??;
    n.set_mqtt_status("connected");
    tracing::debug!("Home Assistant MQTT: connected to {host}:{port} as {id}");
    client.publish_retained(STATUS_TOPIC, b"online").await?;
    // The topics accounts listen to for their sensors.
    let inputs = mqtt_inputs::all(n.pool()).await.map_err(io::Error::other)?;
    let topics: HashSet<&str> = inputs.iter().map(|i| i.topic.as_str()).collect();
    for topic in topics {
        tracing::debug!("Home Assistant MQTT: listening to {topic}");
        client.subscribe(topic).await?;
    }
    let mut publisher = Publisher::new(&s.mqtt_prefix);
    publisher.publish_all(n, &mut client).await?;
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    let mut refresh = tokio::time::interval(REFRESH);
    refresh.tick().await;
    let mut tick = Tick::new();
    tick.set(publisher.ticking());
    let mut flush: Option<Instant> = None;
    enum Step {
        Ping,
        Refresh,
        Tick,
        Reload,
        Changed,
        Flush,
        Read(io::Result<Packet>),
    }
    loop {
        // Only the read borrows the client here; the rest is done below.
        let step = tokio::select! {
            _ = ping.tick() => Step::Ping,
            _ = refresh.tick() => Step::Refresh,
            _ = tick.wait(), if tick.on => Step::Tick,
            _ = n.mqtt_reload.notified() => Step::Reload,
            change = rx.recv() => match change {
                Err(RecvError::Closed) => Step::Reload,
                _ => Step::Changed,
            },
            _ = tokio::time::sleep_until(flush.unwrap_or_else(Instant::now)), if flush.is_some() => Step::Flush,
            packet = client.next() => Step::Read(packet),
        };
        match step {
            Step::Ping => client.ping().await?,
            Step::Refresh => publisher.publish_all(n, &mut client).await?,
            Step::Tick => publisher.publish_tick(n, &mut client).await?,
            Step::Reload => {
                // Leaving on purpose: say so, since no will follows a goodbye.
                let _ = client.publish_retained(STATUS_TOPIC, b"offline").await;
                let _ = client.disconnect().await;
                return Ok(());
            }
            Step::Changed => {
                flush.get_or_insert(Instant::now() + SETTLE);
            }
            Step::Flush => {
                flush = None;
                publisher.publish_all(n, &mut client).await?;
            }
            // Reading also notices a dropped connection.
            Step::Read(packet) => {
                if let Packet::Publish { topic, payload } = packet? {
                    tracing::trace!(
                        "Home Assistant MQTT: {topic} sent {}",
                        crate::logging::mask::bytes(&payload)
                    );
                    heard(n, events, kept, &inputs, &topic, &payload).await;
                }
            }
        }
        tick.set(publisher.ticking());
    }
}

/// The minute's tick for the dryers' minutes left. Off, it isn't waited on;
/// turned on, its first tick is a minute later, and ticks it missed (off,
/// or busy publishing) aren't made up in a burst.
struct Tick {
    interval: tokio::time::Interval,
    on: bool,
}

impl Tick {
    fn new() -> Self {
        let mut interval = tokio::time::interval_at(Instant::now() + TICK, TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Self {
            interval,
            on: false,
        }
    }

    fn set(&mut self, on: bool) {
        if on && !self.on {
            self.interval.reset();
        }
        self.on = on;
    }

    async fn wait(&mut self) {
        self.interval.tick().await;
    }
}

/// A message on a topic an account listens to.
async fn heard(
    n: &Notifier,
    events: &Events,
    kept: &mut ingest::Kept,
    inputs: &[mqtt_inputs::MqttInput],
    topic: &str,
    payload: &[u8],
) {
    for input in inputs.iter().filter(|i| i.topic == topic) {
        let (said, changed) = ingest::take(n.pool(), kept, input, payload).await;
        if let Err(e) = mqtt_inputs::heard(n.pool(), input.id, &said).await {
            tracing::warn!("MQTT topic {topic}: {e}");
        }
        if let Some(owner) = changed {
            let users = crate::events::audience(n.pool(), owner)
                .await
                .unwrap_or_else(|_| vec![owner]);
            events.send(Change {
                topic: "spools".into(),
                client: None,
                users,
            });
        }
    }
}

/// Publishes every account's sensors once, over a connected client: what
/// the connection does at the start. For tests and tools.
pub async fn publish_once<S>(n: &Notifier, c: &mut Client<S>, prefix: &str) -> io::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    Publisher::new(prefix).publish(n, c).await
}

/// What has been announced over one connection, so the next round of
/// publishing sends discovery only for what's new or renamed, and takes
/// back what's gone.
pub struct Publisher {
    prefix: String,
    /// The spool sensors announced for each account, to take back when a
    /// spool is no longer open.
    spools: HashMap<Uuid, HashSet<Uuid>>,
    /// Accounts whose summary sensors are announced.
    announced: HashSet<Uuid>,
    /// The dryers announced for each account, with the name they were
    /// announced under, to announce again when renamed and take back when
    /// deleted.
    dryers: HashMap<Uuid, HashMap<Uuid, String>>,
    /// The accounts, with their names, where a dry with a planned time is
    /// running, whose dryers' minutes left are published every minute.
    timed: HashMap<Uuid, String>,
}

/// The summary sensors: key, name, unit, icon.
const SENSORS: &[(&str, &str, Option<&str>, &str)] = &[
    ("spools", "Spools", None, "mdi:printer-3d-nozzle"),
    (
        "remaining_kg",
        "Filament left",
        Some("kg"),
        "mdi:weight-kilogram",
    ),
    ("low_stock", "Low spools", None, "mdi:alert"),
    (
        "prints_waiting",
        "Prints needing a spool",
        None,
        "mdi:receipt-text-clock",
    ),
    (
        "drying_due",
        "Spools due for drying",
        None,
        "mdi:water-percent-alert",
    ),
];

/// A dryer's sensors: component, key, name after the dryer's, the field
/// of its topic, unit, device class, icon.
type DryerSensor = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
);
const DRYER_SENSORS: &[DryerSensor] = &[
    (
        "binary_sensor",
        "drying",
        "drying",
        "drying",
        None,
        Some("running"),
        "mdi:heat-wave",
    ),
    (
        "sensor",
        "spools",
        "spools",
        "spool_count",
        None,
        None,
        "mdi:printer-3d-nozzle",
    ),
    (
        "sensor",
        "temperature",
        "temperature",
        "temperature_c",
        Some("°C"),
        Some("temperature"),
        "mdi:thermometer",
    ),
    (
        "sensor",
        "started_at",
        "started",
        "started_at",
        None,
        Some("timestamp"),
        "mdi:clock-start",
    ),
    (
        "sensor",
        "ends_at",
        "ends",
        "ends_at",
        None,
        Some("timestamp"),
        "mdi:clock-end",
    ),
    (
        "sensor",
        "time_left",
        "time left",
        "time_left_min",
        Some("min"),
        Some("duration"),
        "mdi:timer-sand",
    ),
];

/// A dryer's values: on while anything dries in it, the spools by slot,
/// and for the dry, the highest temperature, the first start, and the last
/// end (none while a spool dries until stopped) with the minutes left to
/// it, rounded up.
fn dryer_state(d: &dryers::Dryer, at: DateTime<Utc>) -> Value {
    let s = &d.drying;
    let sessions: Vec<_> = s
        .iter()
        .map(|s| (s.temperature_c, s.started_at, s.ends_at))
        .collect();
    let dry = Dry::of(&sessions, at);
    let spools: Vec<Value> = s
        .iter()
        .map(|s| {
            json!({
                "slot": s.slot,
                "spool_id": s.spool_id,
                "name": s.spool_name,
                "temperature_c": s.temperature_c,
                "started_at": s.started_at,
                "ends_at": s.ends_at,
            })
        })
        .collect();
    json!({
        "name": d.name,
        "model": d.model,
        "slots": d.slots,
        "drying": !s.is_empty(),
        "spool_count": s.len(),
        "spools": spools,
        "temperature_c": dry.temperature_c,
        "started_at": dry.started_at,
        "ends_at": dry.ends_at,
        "time_left_min": dry.time_left_min,
    })
}

/// A session's temperature, start and end.
type Session = (Option<i16>, DateTime<Utc>, Option<DateTime<Utc>>);

/// What a dryer shows for the sessions in it.
#[derive(Debug, Default, PartialEq)]
struct Dry {
    temperature_c: Option<i16>,
    started_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
    time_left_min: Option<i64>,
}

impl Dry {
    /// From the sessions, at `at`.
    fn of(sessions: &[Session], at: DateTime<Utc>) -> Self {
        let ends_at = if sessions.iter().all(|s| s.2.is_some()) {
            sessions.iter().filter_map(|s| s.2).max()
        } else {
            None
        };
        Self {
            temperature_c: sessions.iter().filter_map(|s| s.0).max(),
            started_at: sessions.iter().map(|s| s.1).min(),
            ends_at,
            time_left_min: ends_at.map(|e| ((e - at).num_seconds().max(0) + 59) / 60),
        }
    }
}

fn device(user: Uuid, username: &str) -> Value {
    json!({
        "identifiers": [format!("rollcall_{}", user.simple())],
        "name": format!("Rollcall {username}"),
        "manufacturer": "Rollcall",
        "model": "Filament inventory",
    })
}

fn spool_label(s: &SpoolView) -> String {
    let product = s.product_name.as_deref().unwrap_or(&s.material_code);
    format!("{} {product} {}", s.brand_name, s.color_name)
}

impl Publisher {
    /// Nothing announced yet, with discovery under `prefix`.
    pub fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.to_string(),
            spools: HashMap::new(),
            announced: HashSet::new(),
            dryers: HashMap::new(),
            timed: HashMap::new(),
        }
    }

    /// Whether a dry with a planned time is running, as of the last round:
    /// the minutes left are then worth publishing every minute.
    pub fn ticking(&self) -> bool {
        !self.timed.is_empty()
    }

    /// Publishes every account's sensors: discovery for what's new or
    /// renamed since the last time, the values, and empty discovery for
    /// what's gone. For tests and tools.
    pub async fn publish<S>(&mut self, n: &Notifier, c: &mut Client<S>) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        self.publish_all(n, c).await
    }

    /// One round of the minute's tick: the dryers of the accounts with a
    /// timed dry running. For tests and tools.
    pub async fn publish_tick<S>(&mut self, n: &Notifier, c: &mut Client<S>) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        self.publish_dryers(n, c).await
    }

    async fn users(n: &Notifier) -> io::Result<Vec<(Uuid, String)>> {
        n.pool()
            .all(q("SELECT id, username FROM users ORDER BY username"))
            .await
            .map_err(io::Error::other)
    }

    /// Only the dryers of the accounts with a timed dry running: what the
    /// minute's tick sends.
    async fn publish_dryers<S>(&mut self, n: &Notifier, c: &mut Client<S>) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let timed: Vec<(Uuid, String)> = self.timed.clone().into_iter().collect();
        for (user, username) in timed {
            if !self.publish_user_dryers(n, c, user, &username).await? {
                self.timed.remove(&user);
            }
        }
        Ok(())
    }

    async fn publish_all<S>(&mut self, n: &Notifier, c: &mut Client<S>) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let mut timed = HashMap::new();
        for (user, username) in Self::users(n).await? {
            self.publish_user(n, c, user, &username).await?;
            if self.publish_user_dryers(n, c, user, &username).await? {
                timed.insert(user, username);
            }
        }
        self.timed = timed;
        Ok(())
    }

    /// An account's dryers. Says whether a dry with a planned time runs in
    /// one.
    async fn publish_user_dryers<S>(
        &mut self,
        n: &Notifier,
        c: &mut Client<S>,
        user: Uuid,
        username: &str,
    ) -> io::Result<bool>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let list = dryers::list(n.pool(), user)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        let node = format!("rollcall_{}", user.simple());
        let base = format!("rollcall/{}", user.simple());
        let dev = device(user, username);
        let had = self.dryers.entry(user).or_default();
        let now: HashMap<Uuid, String> = list.iter().map(|d| (d.id, d.name.clone())).collect();
        for gone in had
            .keys()
            .filter(|id| !now.contains_key(id))
            .copied()
            .collect::<Vec<_>>()
        {
            for (component, key, ..) in DRYER_SENSORS {
                c.publish_retained(
                    &format!(
                        "{}/{component}/{node}/dryer_{}_{key}/config",
                        self.prefix,
                        gone.simple()
                    ),
                    b"",
                )
                .await?;
            }
            c.publish_retained(&format!("{base}/dryer/{}", gone.simple()), b"")
                .await?;
        }
        let at = Utc::now();
        let mut timed = false;
        for d in &list {
            let topic = format!("{base}/dryer/{}", d.id.simple());
            if had.get(&d.id) != Some(&d.name) {
                for (component, key, name, field, unit, class, icon) in DRYER_SENSORS {
                    let object = format!("dryer_{}_{key}", d.id.simple());
                    let mut cfg = json!({
                        "name": format!("{} {name}", d.name),
                        "unique_id": format!("{node}_{object}"),
                        "state_topic": topic,
                        "icon": icon,
                        "availability_topic": STATUS_TOPIC,
                        "device": dev,
                    });
                    if *component == "binary_sensor" {
                        cfg["value_template"] =
                            json!(format!("{{{{ 'ON' if value_json.{field} else 'OFF' }}}}"));
                    } else {
                        // A null renders as None, which Home Assistant
                        // takes as unknown.
                        cfg["value_template"] = json!(format!("{{{{ value_json.{field} }}}}"));
                    }
                    if let Some(u) = unit {
                        cfg["unit_of_measurement"] = json!(u);
                    }
                    if let Some(class) = class {
                        cfg["device_class"] = json!(class);
                    }
                    if matches!(*key, "spools" | "temperature" | "time_left") {
                        cfg["state_class"] = json!("measurement");
                    }
                    if *key == "spools" {
                        cfg["json_attributes_topic"] = json!(topic);
                        cfg["json_attributes_template"] =
                            json!("{{ {'spools': value_json.spools} | tojson }}");
                    }
                    c.publish_retained(
                        &format!("{}/{component}/{node}/{object}/config", self.prefix),
                        cfg.to_string().as_bytes(),
                    )
                    .await?;
                }
            }
            timed |= d.drying.iter().any(|s| s.ends_at.is_some());
            c.publish_retained(&topic, dryer_state(d, at).to_string().as_bytes())
                .await?;
        }
        *had = now;
        Ok(timed)
    }

    async fn publish_user<S>(
        &mut self,
        n: &Notifier,
        c: &mut Client<S>,
        user: Uuid,
        username: &str,
    ) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let pool = n.pool();
        let err = |e: crate::error::AppError| io::Error::other(e.to_string());
        let st = stats::inventory_stats(pool, user).await.map_err(err)?;
        let mine: Vec<SpoolView> = spools::list_spools(pool, user, &SpoolFilter::default())
            .await
            .map_err(err)?
            .into_iter()
            .filter(|s| s.owner_id == user)
            .collect();
        let waiting = prints::list(
            pool,
            user,
            &PrintFilter {
                pending: true,
                project_id: None,
                model_id: None,
                limit: Some(500),
            },
        )
        .await
        .map_err(err)?
        .len();
        let node = format!("rollcall_{}", user.simple());
        let base = format!("rollcall/{}", user.simple());
        let dev = device(user, username);

        if self.announced.insert(user) {
            for (key, name, unit, icon) in SENSORS {
                let mut cfg = json!({
                    "name": name,
                    "unique_id": format!("{node}_{key}"),
                    "object_id": format!("rollcall_{username}_{key}"),
                    "state_topic": format!("{base}/state"),
                    "value_template": format!("{{{{ value_json.{key} }}}}"),
                    "state_class": "measurement",
                    "icon": icon,
                    "availability_topic": STATUS_TOPIC,
                    "device": dev,
                });
                if let Some(u) = unit {
                    cfg["unit_of_measurement"] = json!(u);
                }
                c.publish_retained(
                    &format!("{}/sensor/{node}/{key}/config", self.prefix),
                    cfg.to_string().as_bytes(),
                )
                .await?;
            }
        }
        let state = json!({
            "spools": st.spools_in_stock,
            "remaining_kg": st.remaining_kg,
            "low_stock": st.low_stock_count,
            "prints_waiting": waiting,
            "drying_due": mine.iter().filter(|s| s.needs_drying).count(),
        });
        c.publish_retained(&format!("{base}/state"), state.to_string().as_bytes())
            .await?;

        // A sensor for each open spool, with its grams left.
        let open: Vec<&SpoolView> = mine
            .iter()
            .filter(|s| matches!(s.status, SpoolStatus::Active | SpoolStatus::Drying))
            .collect();
        let had = self.spools.entry(user).or_default();
        let now: HashSet<Uuid> = open.iter().map(|s| s.id).collect();
        for gone in had.difference(&now).copied().collect::<Vec<_>>() {
            let object = format!("spool_{}", gone.simple());
            c.publish_retained(
                &format!("{}/sensor/{node}/{object}/config", self.prefix),
                b"",
            )
            .await?;
            c.publish_retained(&format!("{base}/spool/{}", gone.simple()), b"")
                .await?;
        }
        for s in &open {
            let object = format!("spool_{}", s.id.simple());
            let topic = format!("{base}/spool/{}", s.id.simple());
            if !had.contains(&s.id) {
                let cfg = json!({
                    "name": spool_label(s),
                    "unique_id": format!("{node}_{object}"),
                    "state_topic": topic,
                    "value_template": "{{ value_json.remaining_g }}",
                    "json_attributes_topic": topic,
                    "unit_of_measurement": "g",
                    "device_class": "weight",
                    "state_class": "measurement",
                    "icon": "mdi:printer-3d-nozzle",
                    "availability_topic": STATUS_TOPIC,
                    "device": dev,
                });
                c.publish_retained(
                    &format!("{}/sensor/{node}/{object}/config", self.prefix),
                    cfg.to_string().as_bytes(),
                )
                .await?;
            }
            let state = json!({
                "remaining_g": s.remaining_weight_g,
                "remaining_pct": s.remaining_pct,
                "brand": s.brand_name,
                "material": s.material_code,
                "color": s.color_name,
                "color_hex": s.color_hex,
                "location": s.location_name,
                "label_code": s.label_code,
                "needs_drying": s.needs_drying,
            });
            c.publish_retained(&topic, state.to_string().as_bytes())
                .await?;
        }
        *had = now;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// How often the tick fires in the next `secs` seconds.
    async fn count(tick: &mut Tick, secs: u64) -> usize {
        let until = Instant::now() + Duration::from_secs(secs);
        let mut n = 0;
        loop {
            tokio::select! {
                _ = tick.wait() => n += 1,
                _ = tokio::time::sleep_until(until) => return n,
            }
        }
    }

    /// Turned on after a long time off, the minute's tick waits a minute
    /// instead of firing for every minute it was off.
    #[tokio::test(start_paused = true)]
    async fn the_tick_does_not_catch_up() {
        let mut tick = Tick::new();
        tick.set(false);
        tokio::time::sleep(Duration::from_secs(2 * 60 * 60)).await;
        tick.set(true);
        assert_eq!(count(&mut tick, 5).await, 0);
        assert_eq!(count(&mut tick, 3 * 60).await, 3);
        // Left on but not waited on (a long publish), it still doesn't burst.
        tokio::time::sleep(Duration::from_secs(10 * 60)).await;
        assert!(count(&mut tick, 5).await <= 1);
    }

    fn at(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap() + chrono::Duration::minutes(min)
    }

    #[test]
    fn a_dry_sums_up_its_batches() {
        // Nothing drying: nothing known.
        assert_eq!(Dry::of(&[], at(0)), Dry::default());
        // Two batches: the highest temperature, the first start, the last
        // end, and the minutes to it, rounded up.
        let dry = Dry::of(
            &[
                (Some(55), at(0), Some(at(240))),
                (Some(65), at(10), Some(at(70))),
                (None, at(20), Some(at(80))),
            ],
            at(100) + chrono::Duration::seconds(30),
        );
        assert_eq!(
            dry,
            Dry {
                temperature_c: Some(65),
                started_at: Some(at(0)),
                ends_at: Some(at(240)),
                time_left_min: Some(140),
            }
        );
        // One until stopped: no end, nor time left.
        let dry = Dry::of(
            &[(Some(55), at(0), Some(at(240))), (None, at(5), None)],
            at(1),
        );
        assert_eq!((dry.ends_at, dry.time_left_min), (None, None));
        assert_eq!(dry.started_at, Some(at(0)));
        // Time up but not ended yet: none left, not less.
        let dry = Dry::of(&[(None, at(0), Some(at(60)))], at(90));
        assert_eq!(dry.time_left_min, Some(0));
    }
}
