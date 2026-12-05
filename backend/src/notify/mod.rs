//! Notifications: tells you, through ntfy, a webhook, email or Home
//! Assistant, when a spool runs low, a print needs a spool picked, or an open
//! spool is due for drying. Each is told once; when it clears it can be
//! told again. It counts as told once a channel has taken it, so an outage
//! holds it back instead of losing it. Also runs the Home Assistant MQTT
//! sensors (`homeassistant`).

pub mod homeassistant;

use crate::{
    db::Db,
    error::AppResult,
    events::Events,
    models::{PrintFilter, SpoolFilter, SpoolView},
    repo::{
        notifications::{self, Channel, ServerRow},
        prints, reorder, spools,
    },
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::broadcast::error::RecvError, time::Instant};
use uuid::Uuid;

/// How often everything is checked, for drying that comes due with time.
const SWEEP: Duration = Duration::from_secs(15 * 60);
/// How long after a change to check, so a burst of changes is one check.
const SETTLE: Duration = Duration::from_secs(5);
/// How long a channel that failed is left alone; doubles with each failure
/// in a row, up to `SWEEP`. Also how often the ones left alone are looked at.
const REST: Duration = Duration::from_secs(60);

/// A channel that failed, and when to try it again.
struct Rest {
    owner: Uuid,
    failures: u32,
    until: Instant,
    /// What it was set to when it failed: changed, it's tried straight away.
    settings: u64,
}

fn rest_after(failures: u32) -> Duration {
    REST.saturating_mul(1 << failures.saturating_sub(1).min(10))
        .min(SWEEP)
}

fn settings(c: &Channel) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&c.kind, &c.url, &c.token, &c.target).hash(&mut h);
    h.finish()
}
/// Changes under these API paths can start or clear an event.
const TOPICS: &[&str] = &[
    "spools",
    "prints",
    "settings",
    "materials",
    "filaments",
    "locations",
    "notifications",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Event {
    LowStock,
    Reorder,
    PrintPending,
    DryingDue,
    Test,
}

impl Event {
    fn key(self) -> &'static str {
        match self {
            Self::LowStock => "low_stock",
            Self::Reorder => "reorder",
            Self::PrintPending => "print_pending",
            Self::DryingDue => "drying_due",
            Self::Test => "test",
        }
    }
    fn wanted(self, c: &Channel) -> bool {
        match self {
            // Running low covers both a spool and a filament to reorder.
            Self::LowStock | Self::Reorder => c.on_low_stock,
            Self::PrintPending => c.on_print_pending,
            Self::DryingDue => c.on_drying_due,
            Self::Test => true,
        }
    }
}

/// One thing to tell: a spool or a print.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Item {
    pub id: Uuid,
    pub name: String,
    /// "120 g left".
    pub detail: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub event: Event,
    pub title: String,
    pub items: Vec<Item>,
    /// The page to open, under the app, like `/prints?pending`.
    pub path: String,
}

impl Message {
    fn body(&self) -> String {
        if self.items.is_empty() {
            return "Notifications from Rollcall reach you here.".into();
        }
        self.items
            .iter()
            .map(|i| match &i.detail {
                Some(d) => format!("{}: {d}", i.name),
                None => i.name.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub use crate::net::LOCAL_OFF;

pub struct Notifier {
    pool: Db,
    http: reqwest::Client,
    /// For channels of non-admins: never reaches the machine Rollcall runs
    /// on or a link-local address, by name or by redirect.
    network_http: reqwest::Client,
    /// For channels of non-admins while local network addresses are off for
    /// them: refuses names with a local address, and redirects to one.
    public_http: reqwest::Client,
    /// The address Rollcall is reached at, for links (`PUBLIC_URL`).
    public_url: Option<String>,
    mqtt_status: Mutex<String>,
    mqtt_reload: tokio::sync::Notify,
    /// Channels that failed, by id, until they deliver again.
    resting: Mutex<HashMap<Uuid, Rest>>,
    /// One check at a time, so two can't tell the same thing.
    scanning: tokio::sync::Mutex<()>,
}

fn spool_name(s: &SpoolView) -> String {
    let product = s.product_name.as_deref().unwrap_or(&s.material_code);
    let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
    if let Some(code) = &s.label_code {
        name.push_str(&format!(" ({code})"));
    }
    name
}

fn grams(g: rust_decimal::Decimal) -> String {
    format!("{} g left", g.round_dp(0))
}

impl Notifier {
    pub fn new(pool: Db, public_url: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            pool,
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .build()
                .expect("an HTTP client"),
            network_http: crate::net::Reach::Network
                .client(
                    reqwest::Client::builder()
                        .connect_timeout(Duration::from_secs(10))
                        .timeout(Duration::from_secs(30)),
                )
                .build()
                .expect("an HTTP client"),
            public_http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                // A proxy from the environment would look names up itself.
                .no_proxy()
                .dns_resolver(Arc::new(crate::net::PublicOnly))
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    if attempt.previous().len() >= 10 {
                        attempt.error("too many redirects")
                    } else if crate::net::is_private_literal(attempt.url()) {
                        attempt.error("redirect to a local network address")
                    } else {
                        attempt.follow()
                    }
                }))
                .build()
                .expect("an HTTP client"),
            public_url: public_url.map(|u| u.trim_end_matches('/').to_string()),
            mqtt_status: Mutex::new("off".into()),
            mqtt_reload: tokio::sync::Notify::new(),
            resting: Mutex::new(HashMap::new()),
            scanning: tokio::sync::Mutex::new(()),
        })
    }

    /// Starts checking for events, and the Home Assistant sensors.
    pub fn start(self: &Arc<Self>, events: &Events) {
        let me = self.clone();
        let mut rx = events.subscribe();
        let events_ = events.clone();
        tokio::spawn(async move {
            // The server shutting down: a check that's running finishes, no
            // other starts.
            let closed = events_.closed();
            tokio::pin!(closed);
            let mut dirty: HashSet<Uuid> = HashSet::new();
            let mut flush: Option<Instant> = None;
            let mut sweep = tokio::time::interval(SWEEP);
            let mut retry = tokio::time::interval(REST);
            // After a long check, one look, not one for each minute missed.
            retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = &mut closed => break,
                    _ = sweep.tick() => me.scan_all().await,
                    // Something is held back for a channel that failed.
                    _ = retry.tick() => {
                        for user in me.rested() {
                            if let Err(e) = me.scan(user).await {
                                tracing::warn!("notifications: {e}");
                            }
                        }
                    }
                    change = rx.recv() => match change {
                        Ok(c) if TOPICS.contains(&c.topic.as_str()) => {
                            dirty.extend(c.users.iter().copied());
                            flush.get_or_insert(Instant::now() + SETTLE);
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => me.scan_all().await,
                        Err(RecvError::Closed) => break,
                    },
                    _ = tokio::time::sleep_until(flush.unwrap_or_else(Instant::now)), if flush.is_some() => {
                        flush = None;
                        for user in dirty.drain() {
                            if let Err(e) = me.scan(user).await {
                                tracing::warn!("notifications: {e}");
                            }
                        }
                    }
                }
            }
        });
        homeassistant::spawn(self.clone(), events);
    }

    async fn scan_all(&self) {
        let owners: Vec<Uuid> = match notifications::enabled(&self.pool, None).await {
            Ok(c) => c.into_iter().map(|c| c.owner_id).collect(),
            Err(e) => {
                tracing::warn!("notifications: {e}");
                return;
            }
        };
        let owners: HashSet<Uuid> = owners.into_iter().collect();
        for owner in owners {
            if let Err(e) = self.scan(owner).await {
                tracing::warn!("notifications: {e}");
            }
        }
    }

    /// What's true now for an account, by event key.
    async fn current(&self, owner: Uuid) -> AppResult<BTreeMap<String, (Event, Item)>> {
        let mut now = BTreeMap::new();
        let mine: Vec<SpoolView> = spools::list_spools(&self.pool, owner, &SpoolFilter::default())
            .await?
            .into_iter()
            .filter(|s| s.owner_id == owner)
            .collect();
        for s in &mine {
            if s.is_low_stock {
                now.insert(
                    format!("low:{}", s.id),
                    (
                        Event::LowStock,
                        Item {
                            id: s.id,
                            name: spool_name(s),
                            detail: Some(grams(s.remaining_weight_g)),
                        },
                    ),
                );
            }
            if s.needs_drying
                && let Some(by) = s.dry_by
            {
                now.insert(
                    format!("dry:{}:{}", s.id, by.format("%Y-%m-%d")),
                    (
                        Event::DryingDue,
                        Item {
                            id: s.id,
                            name: spool_name(s),
                            detail: None,
                        },
                    ),
                );
            }
        }
        for r in reorder::list(&self.pool, owner).await? {
            now.insert(
                format!("reorder:{}", r.filament_id),
                (
                    Event::Reorder,
                    Item {
                        id: r.filament_id,
                        name: r.name,
                        detail: Some(format!(
                            "{} of {} spools left",
                            r.spools_left, r.reorder_below
                        )),
                    },
                ),
            );
        }
        let waiting = prints::list(
            &self.pool,
            owner,
            &PrintFilter {
                pending: true,
                project_id: None,
                model_id: None,
                limit: Some(100),
            },
        )
        .await?;
        for p in waiting {
            now.insert(
                format!("print:{}", p.id),
                (
                    Event::PrintPending,
                    Item {
                        id: p.id,
                        name: p.name,
                        detail: None,
                    },
                ),
            );
        }
        Ok(now)
    }

    /// Whether a channel failed a moment ago and is being left alone.
    fn resting(&self, c: &Channel) -> bool {
        self.resting.lock().is_ok_and(|r| {
            r.get(&c.id)
                .is_some_and(|r| r.settings == settings(c) && r.until > Instant::now())
        })
    }

    /// Notes how a send went: a failure rests the channel, longer each time.
    fn went(&self, c: &Channel, ok: bool) {
        let Ok(mut resting) = self.resting.lock() else {
            return;
        };
        if ok {
            resting.remove(&c.id);
            return;
        }
        let settings = settings(c);
        let failures = match resting.get(&c.id) {
            Some(r) if r.settings == settings => r.failures + 1,
            _ => 1,
        };
        resting.insert(
            c.id,
            Rest {
                owner: c.owner_id,
                failures,
                until: Instant::now() + rest_after(failures),
                settings,
            },
        );
    }

    /// The accounts with a channel whose rest is over.
    fn rested(&self) -> HashSet<Uuid> {
        let now = Instant::now();
        self.resting
            .lock()
            .map(|r| {
                r.values()
                    .filter(|r| r.until <= now)
                    .map(|r| r.owner)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Forgets the failures of an account's channels, but for `held`, the
    /// ones something is held back for: the rest get the next thing straight
    /// away, and nothing is looked at again on their account.
    fn wake(&self, owner: Uuid, held: &HashSet<Uuid>) {
        if let Ok(mut resting) = self.resting.lock() {
            resting.retain(|id, r| r.owner != owner || held.contains(id));
        }
    }

    /// Tells an account's channels what's new since the last check. Something
    /// is remembered as told once a channel took it (or none wants it), so
    /// with every channel down it's told when one is back. A channel that
    /// failed is left alone for a while (`REST`) instead of tried on every
    /// change.
    pub async fn scan(&self, owner: Uuid) -> AppResult<()> {
        let _one = self.scanning.lock().await;
        let channels = notifications::enabled(&self.pool, Some(owner)).await?;
        if channels.is_empty() {
            self.wake(owner, &HashSet::new());
            return Ok(());
        }
        let now = self.current(owner).await?;
        let told: HashSet<String> = notifications::told(&self.pool, owner)
            .await?
            .into_iter()
            .collect();
        let gone: Vec<String> = told
            .iter()
            .filter(|k| !now.contains_key(*k))
            .cloned()
            .collect();
        notifications::forget(&self.pool, owner, &gone).await?;
        let mut by_event: BTreeMap<Event, (Vec<String>, Vec<Item>)> = BTreeMap::new();
        for (key, (event, item)) in now.iter().filter(|(k, _)| !told.contains(*k)) {
            let (keys, items) = by_event.entry(*event).or_default();
            keys.push(key.clone());
            items.push(item.clone());
        }

        // Decided once, so a channel that fails one message still gets the others.
        let awake: HashSet<Uuid> = channels
            .iter()
            .filter(|c| !self.resting(c))
            .map(|c| c.id)
            .collect();
        let mut tried: HashSet<Uuid> = HashSet::new();
        let mut failed: HashSet<Uuid> = HashSet::new();
        let mut held: HashSet<Uuid> = HashSet::new();
        for (event, (keys, items)) in by_event {
            let msg = message(event, items);
            let wanted: Vec<&Channel> = channels.iter().filter(|c| event.wanted(c)).collect();
            // Nobody wants it: it's not kept for a channel that might, later.
            let mut delivered = wanted.is_empty();
            for c in wanted.iter().filter(|c| awake.contains(&c.id)) {
                let result = self.send(c, &msg).await;
                tried.insert(c.id);
                match &result {
                    Ok(()) => delivered = true,
                    Err(_) => {
                        failed.insert(c.id);
                    }
                }
                if let Err(e) =
                    notifications::sent(&self.pool, c.id, result.as_ref().err().map(String::as_str))
                        .await
                {
                    tracing::warn!("notifications: {e}");
                }
            }
            if delivered {
                notifications::remember(&self.pool, owner, &keys).await?;
            } else {
                held.extend(wanted.iter().map(|c| c.id));
            }
        }
        for c in channels.iter().filter(|c| tried.contains(&c.id)) {
            self.went(c, !failed.contains(&c.id));
        }
        self.wake(owner, &held);
        Ok(())
    }

    /// Sends a test message; the error is the reason, in plain words.
    pub async fn test(&self, c: &Channel) -> Result<(), String> {
        let msg = Message {
            event: Event::Test,
            title: "Rollcall test".into(),
            items: Vec::new(),
            path: "/settings#notifications".into(),
        };
        let result = self.send(c, &msg).await;
        if result.is_ok() {
            // It works again: what was held back for it goes on the next check.
            self.went(c, true);
        }
        notifications::sent(&self.pool, c.id, result.as_ref().err().map(String::as_str))
            .await
            .map_err(|e| e.to_string())?;
        result
    }

    fn link(&self, path: &str) -> Option<String> {
        self.public_url.as_ref().map(|u| format!("{u}{path}"))
    }

    async fn send(&self, c: &Channel, msg: &Message) -> Result<(), String> {
        let body = msg.body();
        let link = self.link(&msg.path);
        let reach = crate::repo::accounts::reach(&self.pool, c.owner_id)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(url) = c.url.as_deref().filter(|u| !u.trim().is_empty())
            && reach.refuses_target(url).await
        {
            return Err(reach.why().into());
        }
        let http = match reach {
            crate::net::Reach::Anywhere => &self.http,
            crate::net::Reach::Network => &self.network_http,
            crate::net::Reach::Public => &self.public_http,
        };
        let req = match c.kind.as_str() {
            "ntfy" => {
                let mut r = http
                    .post(c.url.as_deref().unwrap_or_default())
                    .header("Title", msg.title.as_str())
                    .header(
                        "Tags",
                        match msg.event {
                            Event::LowStock => "warning",
                            Event::Reorder => "shopping_cart",
                            Event::PrintPending => "receipt",
                            Event::DryingDue => "droplet",
                            Event::Test => "wave",
                        },
                    )
                    .body(body);
                if let Some(l) = &link {
                    r = r.header("Click", l.as_str());
                }
                r
            }
            "webhook" => http
                .post(c.url.as_deref().unwrap_or_default())
                .json(&json!({
                    "event": msg.event.key(),
                    "title": msg.title,
                    "message": body,
                    "items": msg.items,
                    "url": link,
                })),
            "home_assistant" => {
                let base = c.url.as_deref().unwrap_or_default().trim_end_matches('/');
                let service = c.target.as_deref().unwrap_or("notify");
                let mut data = json!({ "title": msg.title, "message": body });
                if let Some(l) = &link {
                    // The Home Assistant app opens it when you tap the notification.
                    data["data"] = json!({ "url": l, "clickAction": l });
                }
                http.post(format!("{base}/api/services/notify/{service}"))
                    .json(&data)
            }
            "slack" => {
                // Slack's format; Mattermost and Rocket.Chat take it too.
                let mut text = format!("*{}*\n{body}", msg.title);
                if let Some(l) = &link {
                    text.push_str(&format!("\n<{l}|Open in Rollcall>"));
                }
                http.post(c.url.as_deref().unwrap_or_default())
                    .json(&json!({ "text": text }))
            }
            "discord" => {
                let mut embed = json!({
                    "title": msg.title,
                    "description": body,
                    "color": 0xc2410c,
                });
                if let Some(l) = &link {
                    embed["url"] = json!(l);
                }
                http.post(c.url.as_deref().unwrap_or_default())
                    .json(&json!({ "username": "Rollcall", "embeds": [embed] }))
            }
            "telegram" => {
                let mut text = format!("{}\n{body}", msg.title);
                if let Some(l) = &link {
                    text.push_str(&format!("\n{l}"));
                }
                http.post(format!(
                    "https://api.telegram.org/bot{}/sendMessage",
                    c.token.as_deref().unwrap_or_default()
                ))
                .json(
                    &json!({ "chat_id": c.target, "text": text, "disable_web_page_preview": true }),
                )
            }
            "pushover" => {
                let mut form = vec![
                    ("token", c.token.clone().unwrap_or_default()),
                    ("user", c.target.clone().unwrap_or_default()),
                    ("title", msg.title.clone()),
                    ("message", body),
                ];
                if let Some(l) = &link {
                    form.push(("url", l.clone()));
                    form.push(("url_title", "Open in Rollcall".into()));
                }
                http.post("https://api.pushover.net/1/messages.json")
                    .form(&form)
            }
            "gotify" => {
                let base = c.url.as_deref().unwrap_or_default().trim_end_matches('/');
                let mut m = json!({ "title": msg.title, "message": body, "priority": 5 });
                if let Some(l) = &link {
                    m["extras"] = json!({ "client::notification": { "click": { "url": l } } });
                }
                http.post(format!("{base}/message"))
                    .header("X-Gotify-Key", c.token.as_deref().unwrap_or_default())
                    .json(&m)
            }
            "email" => {
                let server = notifications::server(&self.pool)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut text = body;
                if let Some(l) = &link {
                    text.push_str(&format!("\n\n{l}"));
                }
                return send_email(
                    &server,
                    c.target.as_deref().unwrap_or_default(),
                    &msg.title,
                    text,
                )
                .await;
            }
            other => return Err(format!("unknown kind {other}")),
        };
        // The others carry their token in the address or the body.
        let bearer = matches!(c.kind.as_str(), "ntfy" | "webhook" | "home_assistant");
        let req = match c.token.as_deref().filter(|t| bearer && !t.is_empty()) {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let res = req.send().await.map_err(|e| {
            if e.is_timeout() {
                "it didn't answer in time".to_string()
            } else if e.is_connect() {
                "couldn't connect to it".to_string()
            } else {
                // Without the address: Telegram's has the bot token in it.
                e.without_url().to_string()
            }
        })?;
        let status = res.status();
        if status.is_success() {
            Ok(())
        } else if matches!(status.as_u16(), 401 | 403) {
            Err(format!("it refused the token ({status})"))
        } else {
            let text: String = res
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect();
            Err(format!("it answered {status} {text}").trim().to_string())
        }
    }

    pub fn mqtt_status(&self) -> String {
        self.mqtt_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    fn set_mqtt_status(&self, s: impl Into<String>) {
        if let Ok(mut st) = self.mqtt_status.lock() {
            *st = s.into();
        }
    }

    /// The MQTT settings changed: reconnect with them.
    pub fn reload_mqtt(&self) {
        self.mqtt_reload.notify_one();
    }

    pub fn pool(&self) -> &Db {
        &self.pool
    }
}

fn message(event: Event, items: Vec<Item>) -> Message {
    let n = items.len();
    let (title, path) = match event {
        Event::LowStock => (
            if n == 1 {
                "A spool is running low".to_string()
            } else {
                format!("{n} spools are running low")
            },
            "/?low_stock=1".to_string(),
        ),
        Event::Reorder => (
            if n == 1 {
                "Time to reorder a filament".to_string()
            } else {
                format!("Time to reorder {n} filaments")
            },
            "/".to_string(),
        ),
        Event::PrintPending => (
            if n == 1 {
                "A print needs a spool picked".to_string()
            } else {
                format!("{n} prints need a spool picked")
            },
            "/prints?pending".to_string(),
        ),
        Event::DryingDue => (
            if n == 1 {
                "A spool is due for drying".to_string()
            } else {
                format!("{n} spools are due for drying")
            },
            "/".to_string(),
        ),
        Event::Test => ("Rollcall test".to_string(), "/".to_string()),
    };
    // One spool or print: open it.
    let path = match (event, items.as_slice()) {
        (Event::LowStock | Event::DryingDue, [one]) => format!("/spools/{}", one.id),
        _ => path,
    };
    Message {
        event,
        title,
        items,
        path,
    }
}

async fn send_email(
    server: &ServerRow,
    to: &str,
    subject: &str,
    text: String,
) -> Result<(), String> {
    use lettre::{
        AsyncSmtpTransport, AsyncTransport, Message as Mail, Tokio1Executor,
        transport::smtp::authentication::Credentials,
    };
    let Some(host) = server.smtp_host.as_deref() else {
        return Err(
            "no mail server yet: an admin sets one under Settings › Email and Home Assistant"
                .into(),
        );
    };
    let from = server
        .smtp_from
        .as_deref()
        .unwrap_or_default()
        .parse()
        .map_err(|_| "the sender address in Settings isn't valid".to_string())?;
    let to = to
        .parse()
        .map_err(|_| "that email address isn't valid".to_string())?;
    let mail = Mail::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .body(text)
        .map_err(|e| e.to_string())?;
    let mut builder = match server.smtp_security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            host,
        )),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(|e| e.to_string())?
    .timeout(Some(Duration::from_secs(30)));
    if let Some(port) = server.smtp_port {
        builder = builder.port(port as u16);
    }
    if let Some(user) = server.smtp_username.as_deref().filter(|u| !u.is_empty()) {
        builder = builder.credentials(Credentials::new(
            user.to_string(),
            server.smtp_password.clone().unwrap_or_default(),
        ));
    }
    builder
        .build()
        .send(mail)
        .await
        .map(|_| ())
        .map_err(|e| format!("the mail server said: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_channel_rests_longer_each_time() {
        assert_eq!(rest_after(1), REST);
        assert_eq!(rest_after(2), REST * 2);
        assert_eq!(rest_after(4), REST * 8);
        assert_eq!(rest_after(5), SWEEP, "never longer than a sweep");
        assert_eq!(rest_after(u32::MAX), SWEEP);
    }
}
