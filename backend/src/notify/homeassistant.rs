//! Home Assistant sensors over MQTT, with MQTT discovery: each account is a
//! device with its spool count, kilograms left, low spools, prints waiting
//! for a spool and spools due for drying, plus a sensor for each open spool.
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
    repo::{mqtt_inputs, notifications, prints, spools, stats},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::TcpStream,
    sync::broadcast::{Receiver, error::RecvError},
    time::Instant,
};
use uuid::Uuid;

const REFRESH: Duration = Duration::from_secs(5 * 60);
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
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(io::Error::other)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Opens the connection the settings describe.
async fn open(host: &str, port: u16, s: &notifications::ServerRow) -> io::Result<Box<dyn Io>> {
    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect((host, port)))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "couldn't reach the broker"))??;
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
    let mut publisher = Publisher {
        prefix: s.mqtt_prefix.clone(),
        spools: HashMap::new(),
        announced: HashSet::new(),
    };
    publisher.publish_all(n, &mut client).await?;
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    let mut refresh = tokio::time::interval(REFRESH);
    refresh.tick().await;
    let mut flush: Option<Instant> = None;
    enum Step {
        Ping,
        Refresh,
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
    Publisher {
        prefix: prefix.to_string(),
        spools: HashMap::new(),
        announced: HashSet::new(),
    }
    .publish_all(n, c)
    .await
}

struct Publisher {
    prefix: String,
    /// The spool sensors announced for each account, to take back when a
    /// spool is no longer open.
    spools: HashMap<Uuid, HashSet<Uuid>>,
    /// Accounts whose summary sensors are announced.
    announced: HashSet<Uuid>,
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
    async fn publish_all<S>(&mut self, n: &Notifier, c: &mut Client<S>) -> io::Result<()>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let users: Vec<(Uuid, String)> = n
            .pool()
            .all(q("SELECT id, username FROM users ORDER BY username"))
            .await
            .map_err(io::Error::other)?;
        for (user, username) in users {
            self.publish_user(n, c, user, &username).await?;
        }
        Ok(())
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
