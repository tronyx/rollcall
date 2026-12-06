//! Where your notifications go, what has been told, and the server's mail
//! server and MQTT broker (admin only). Secrets are never sent back.

use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const KINDS: &[&str] = &[
    "ntfy",
    "webhook",
    "email",
    "home_assistant",
    "slack",
    "discord",
    "telegram",
    "pushover",
    "gotify",
];

/// The events a channel picks one by one, besides running low, prints that
/// wait and drying, which have their own switches.
pub const EVENTS: &[&str] = &[
    "print_finished",
    "print_failed",
    "printer_offline",
    "printer_error",
    "humidity_high",
    "spool_emptied",
    "drying_finished",
    "maintenance_due",
    "backup_failed",
    "backup_ok",
    "update_available",
];

/// What a new channel is told when it doesn't say: the things that need
/// someone, not the ones that only report.
pub const DEFAULT_EVENTS: &[&str] = &[
    "print_failed",
    "printer_offline",
    "printer_error",
    "humidity_high",
    "maintenance_due",
    "backup_failed",
];

/// A place notifications go. `token` is never sent back.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = NotificationChannel)]
pub struct Channel {
    pub id: Uuid,
    #[serde(skip)]
    pub owner_id: Uuid,
    /// `ntfy`, `webhook`, `email` or `home_assistant`.
    pub kind: String,
    pub name: String,
    /// ntfy: the topic's address. Webhook: where to POST. Home Assistant:
    /// its address, like http://homeassistant.local:8123.
    pub url: Option<String>,
    #[serde(skip)]
    pub token: Option<String>,
    /// Email: the address. Home Assistant: the notify service, like
    /// `mobile_app_pixel`. Webhook: `hmac` to sign the body with the token
    /// instead of sending it.
    pub target: Option<String>,
    pub on_low_stock: bool,
    pub on_print_pending: bool,
    pub on_drying_due: bool,
    /// The other events it's told (`EVENTS`).
    #[sqlx(skip)]
    pub events: Vec<String>,
    #[serde(skip)]
    #[sqlx(rename = "events")]
    pub events_text: String,
    pub enabled: bool,
    pub last_sent_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    /// A token is saved.
    #[sqlx(skip)]
    pub token_set: bool,
}

/// `POST` and `PUT /api/notifications/channels`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveChannel {
    pub kind: String,
    pub name: String,
    pub url: Option<String>,
    /// A new token. Left out keeps the saved one; empty removes it.
    pub token: Option<String>,
    pub target: Option<String>,
    #[serde(default = "yes")]
    pub on_low_stock: bool,
    #[serde(default = "yes")]
    pub on_print_pending: bool,
    #[serde(default = "yes")]
    pub on_drying_due: bool,
    /// The other events (`EVENTS`). Left out, a new channel gets
    /// `DEFAULT_EVENTS` and a saved one keeps its own.
    pub events: Option<Vec<String>>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

const COLUMNS: &str = "id, owner_id, kind, name, url, token, target, on_low_stock, \
    on_print_pending, on_drying_due, events, enabled, last_sent_at, last_error, created_at";

fn finish(mut c: Channel) -> Channel {
    c.token_set = c.token.as_deref().is_some_and(|t| !t.is_empty());
    // It may be stored encrypted (`SECRET_KEY`).
    c.token = crate::secrets::open_opt(c.token);
    c.events = c
        .events_text
        .split(',')
        .map(str::trim)
        .filter(|e| EVENTS.contains(e))
        .map(String::from)
        .collect();
    c
}

pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Channel>> {
    let rows: Vec<Channel> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM notification_channels WHERE owner_id = $1 ORDER BY created_at, id"
            ))
            .bind(me),
        )
        .await?;
    Ok(rows.into_iter().map(finish).collect())
}

/// Every enabled channel, of everyone.
pub async fn enabled(pool: &Db, owner: Option<Uuid>) -> AppResult<Vec<Channel>> {
    let rows: Vec<Channel> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM notification_channels \
                 WHERE enabled AND ($1 IS NULL OR owner_id = $1) ORDER BY created_at, id"
            ))
            .bind(owner),
        )
        .await?;
    Ok(rows.into_iter().map(finish).collect())
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Channel> {
    pool.opt(
        q(format!(
            "SELECT {COLUMNS} FROM notification_channels WHERE id = $1 AND owner_id = $2"
        ))
        .bind(id)
        .bind(me),
    )
    .await?
    .map(finish)
    .ok_or(AppError::NotFound("notification channel"))
}

fn text(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn http_url(u: Option<&str>) -> bool {
    u.and_then(|u| url::Url::parse(u).ok())
        .is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
}

/// Checks the input; `old_token` is the saved token, kept when none is
/// sent, and `old_events` the saved events, likewise.
fn clean(
    input: SaveChannel,
    old_token: Option<String>,
    old_events: Option<Vec<String>>,
) -> AppResult<SaveChannel> {
    let kind = input.kind.trim().to_ascii_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err(AppError::BadRequest(
            "pick ntfy, webhook, email, home_assistant, slack, discord, telegram, pushover or gotify"
                .into(),
        ));
    }
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::BadRequest("a name is 1 to 200 characters".into()));
    }
    // Email, Telegram and Pushover have fixed addresses.
    let url =
        text(input.url).filter(|_| !matches!(kind.as_str(), "email" | "telegram" | "pushover"));
    let target = text(input.target);
    let token = match input.token {
        None => old_token,
        Some(t) => text(Some(t)),
    };
    let events = match input.events.clone().or(old_events) {
        None => DEFAULT_EVENTS.iter().map(|e| e.to_string()).collect(),
        Some(list) => {
            let list: Vec<String> = list.iter().map(|e| e.trim().to_ascii_lowercase()).collect();
            if let Some(unknown) = list.iter().find(|e| !EVENTS.contains(&e.as_str())) {
                return Err(AppError::BadRequest(format!(
                    "{unknown:?} isn't an event; the events are {}",
                    EVENTS.join(", ")
                )));
            }
            // Each once, in the order they're listed in.
            EVENTS
                .iter()
                .filter(|e| list.iter().any(|l| l == *e))
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
        }
    };
    match kind.as_str() {
        "ntfy" if !http_url(url.as_deref()) => {
            return Err(AppError::BadRequest(
                "give the topic's address, like https://ntfy.sh/my-rollcall".into(),
            ));
        }
        "webhook" => {
            if !http_url(url.as_deref()) {
                return Err(AppError::BadRequest(
                    "give the address to send to, starting with http:// or https://".into(),
                ));
            }
            match target.as_deref() {
                None | Some("bearer") => {}
                Some("hmac") if token.is_some() => {}
                Some("hmac") => {
                    return Err(AppError::BadRequest(
                        "add the secret the webhook's body is signed with".into(),
                    ));
                }
                Some(_) => {
                    return Err(AppError::BadRequest(
                        "a webhook's secret is sent as bearer or used for hmac".into(),
                    ));
                }
            }
        }
        "home_assistant" => {
            if !http_url(url.as_deref()) {
                return Err(AppError::BadRequest(
                    "give Home Assistant's address, like http://homeassistant.local:8123".into(),
                ));
            }
            if token.is_none() {
                return Err(AppError::BadRequest(
                    "add a long-lived access token from your Home Assistant profile".into(),
                ));
            }
            if !target
                .as_deref()
                .is_some_and(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            {
                return Err(AppError::BadRequest(
                    "give the notify service, like mobile_app_your_phone".into(),
                ));
            }
        }
        "slack" | "discord" if !http_url(url.as_deref()) => {
            return Err(AppError::BadRequest(
                "paste the channel's incoming webhook address".into(),
            ));
        }
        "telegram" => {
            if token.is_none() {
                return Err(AppError::BadRequest(
                    "add the bot's token from @BotFather".into(),
                ));
            }
            let ok = target.as_deref().is_some_and(|t| {
                t.strip_prefix('-')
                    .unwrap_or(t)
                    .chars()
                    .all(|c| c.is_ascii_digit())
                    || (t.starts_with('@') && t.len() > 1)
            });
            if !ok {
                return Err(AppError::BadRequest(
                    "give the chat id, like 123456789, or a channel like @my_channel".into(),
                ));
            }
        }
        "pushover" => {
            if token.is_none() {
                return Err(AppError::BadRequest(
                    "add your Pushover application's API token".into(),
                ));
            }
            if !target
                .as_deref()
                .is_some_and(|t| t.chars().all(|c| c.is_ascii_alphanumeric()))
            {
                return Err(AppError::BadRequest("give your Pushover user key".into()));
            }
        }
        "gotify" => {
            if !http_url(url.as_deref()) {
                return Err(AppError::BadRequest(
                    "give the Gotify server's address, like http://gotify.local".into(),
                ));
            }
            if token.is_none() {
                return Err(AppError::BadRequest(
                    "add the token of a Gotify application".into(),
                ));
            }
        }
        "email" => {
            let ok = target
                .as_deref()
                .is_some_and(|t| t.parse::<lettre::Address>().is_ok() && t.len() <= 300);
            if !ok {
                return Err(AppError::BadRequest("give an email address".into()));
            }
        }
        _ => {}
    }
    if url.as_deref().is_some_and(|u| u.len() > 1000)
        || token.as_deref().is_some_and(|t| t.len() > 2000)
        || target.as_deref().is_some_and(|t| t.len() > 500)
    {
        return Err(AppError::BadRequest("That's longer than it can be.".into()));
    }
    Ok(SaveChannel {
        kind,
        name,
        url,
        token,
        target,
        events: Some(events),
        ..input
    })
}

pub async fn create(pool: &Db, me: Uuid, input: SaveChannel) -> AppResult<Channel> {
    let c = clean(input, None, None)?;
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO notification_channels
            (id, owner_id, kind, name, url, token, target, on_low_stock, on_print_pending,
             on_drying_due, enabled, created_at, events)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        "#)
        .bind(id)
        .bind(me)
        .bind(c.kind)
        .bind(c.name)
        .bind(c.url)
        .bind(crate::secrets::seal_opt(c.token))
        .bind(c.target)
        .bind(c.on_low_stock)
        .bind(c.on_print_pending)
        .bind(c.on_drying_due)
        .bind(c.enabled)
        .bind(now())
        .bind(c.events.unwrap_or_default().join(",")),
    )
    .await?;
    get(pool, me, id).await
}

pub async fn update(pool: &Db, me: Uuid, id: Uuid, input: SaveChannel) -> AppResult<Channel> {
    let old = get(pool, me, id).await?;
    // A token belongs to one place: it isn't sent somewhere else.
    let keep = (old.kind == input.kind.trim().to_ascii_lowercase()
        && old.url.as_deref() == text(input.url.clone()).as_deref())
    .then_some(old.token)
    .flatten();
    let c = clean(input, keep, Some(old.events))?;
    pool.run(
        q(r#"
        UPDATE notification_channels
        SET kind = $1, name = $2, url = $3, token = $4, target = $5, on_low_stock = $6,
            on_print_pending = $7, on_drying_due = $8, enabled = $9, last_error = NULL,
            events = $11
        WHERE id = $10
        "#)
        .bind(c.kind)
        .bind(c.name)
        .bind(c.url)
        .bind(crate::secrets::seal_opt(c.token))
        .bind(c.target)
        .bind(c.on_low_stock)
        .bind(c.on_print_pending)
        .bind(c.on_drying_due)
        .bind(c.enabled)
        .bind(id)
        .bind(c.events.unwrap_or_default().join(",")),
    )
    .await?;
    get(pool, me, id).await
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM notification_channels WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("notification channel"));
    }
    Ok(())
}

/// Records how the last send went.
pub async fn sent(pool: &Db, id: Uuid, error: Option<&str>) -> AppResult<()> {
    let error = error.map(|e| e.chars().take(500).collect::<String>());
    if error.is_some() {
        pool.run(
            q("UPDATE notification_channels SET last_error = $1 WHERE id = $2")
                .bind(error)
                .bind(id),
        )
        .await?;
    } else {
        pool.run(
            q("UPDATE notification_channels SET last_sent_at = $1, last_error = NULL WHERE id = $2")
                .bind(now())
                .bind(id),
        )
        .await?;
    }
    Ok(())
}

/// The events already told for an account.
pub async fn told(pool: &Db, owner: Uuid) -> AppResult<Vec<String>> {
    Ok(pool
        .column(q("SELECT event_key FROM notification_state WHERE owner_id = $1").bind(owner))
        .await?)
}

pub async fn remember(pool: &Db, owner: Uuid, keys: &[String]) -> AppResult<()> {
    for k in keys {
        pool.run(
            q("INSERT INTO notification_state (owner_id, event_key, created_at) VALUES ($1, $2, $3)")
                .bind(owner)
                .bind(k.as_str())
                .bind(now()),
        )
        .await?;
    }
    Ok(())
}

/// The marks kept for an account under `prefix`, with when each was made:
/// not something told, but when something began (a spool went to dry).
pub async fn marks(
    pool: &Db,
    owner: Uuid,
    prefix: &str,
) -> AppResult<Vec<(String, DateTime<Utc>)>> {
    let all: Vec<(String, DateTime<Utc>)> = pool
        .all(
            q("SELECT event_key, created_at FROM notification_state WHERE owner_id = $1")
                .bind(owner),
        )
        .await?;
    Ok(all
        .into_iter()
        .filter(|(k, _)| k.starts_with(prefix))
        .collect())
}

pub async fn mark(pool: &Db, owner: Uuid, key: &str, at: DateTime<Utc>) -> AppResult<()> {
    pool.run(
        q("INSERT INTO notification_state (owner_id, event_key, created_at) VALUES ($1, $2, $3)")
            .bind(owner)
            .bind(key)
            .bind(at),
    )
    .await?;
    Ok(())
}

pub async fn forget(pool: &Db, owner: Uuid, keys: &[String]) -> AppResult<()> {
    for k in keys {
        pool.run(
            q("DELETE FROM notification_state WHERE owner_id = $1 AND event_key = $2")
                .bind(owner)
                .bind(k.as_str()),
        )
        .await?;
    }
    Ok(())
}

// --- Server settings ----------------------------------------------------

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct ServerRow {
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    pub smtp_security: String,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    pub mqtt_enabled: bool,
    pub mqtt_host: Option<String>,
    pub mqtt_port: Option<i32>,
    pub mqtt_username: Option<String>,
    pub mqtt_password: Option<String>,
    pub mqtt_prefix: String,
    /// `off`, `on` (the broker's certificate is checked) or `insecure`
    /// (encrypted, not checked).
    pub mqtt_tls: String,
    /// The authority that signed the broker's certificate, as PEM.
    pub mqtt_ca: Option<String>,
}

pub async fn server(pool: &Db) -> AppResult<ServerRow> {
    let mut row: ServerRow = pool
        .one(q(r#"
        SELECT smtp_host, smtp_port, smtp_security, smtp_username, smtp_password, smtp_from,
               mqtt_enabled, mqtt_host, mqtt_port, mqtt_username, mqtt_password, mqtt_prefix,
               mqtt_tls, mqtt_ca
        FROM app_settings
        "#))
        .await?;
    // They may be stored encrypted (`SECRET_KEY`).
    row.smtp_password = crate::secrets::open_opt(row.smtp_password);
    row.mqtt_password = crate::secrets::open_opt(row.mqtt_password);
    Ok(row)
}

/// `GET /api/admin/integrations`: the mail server and MQTT broker, without
/// their passwords.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Integrations {
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    /// `starttls`, `tls` or `none`.
    pub smtp_security: String,
    pub smtp_username: Option<String>,
    pub smtp_password_set: bool,
    pub smtp_from: Option<String>,
    pub mqtt_enabled: bool,
    pub mqtt_host: Option<String>,
    pub mqtt_port: Option<i32>,
    pub mqtt_username: Option<String>,
    pub mqtt_password_set: bool,
    pub mqtt_prefix: String,
    /// `off`, `on` or `insecure`.
    pub mqtt_tls: String,
    pub mqtt_ca: Option<String>,
    /// The broker connection now: `off`, `connecting`, `connected`, or the error.
    pub mqtt_status: String,
    /// Saved secrets are encrypted in the database (`SECRET_KEY` is set).
    pub secrets_encrypted: bool,
    /// Saved secrets no key here reads: `SECRET_KEY` is missing or changed.
    pub secrets_unreadable: usize,
}

/// `PUT /api/admin/integrations`. A password left out keeps the saved one;
/// empty removes it.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SaveIntegrations {
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    pub smtp_security: Option<String>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    #[serde(default)]
    pub mqtt_enabled: bool,
    pub mqtt_host: Option<String>,
    pub mqtt_port: Option<i32>,
    pub mqtt_username: Option<String>,
    pub mqtt_password: Option<String>,
    pub mqtt_prefix: Option<String>,
    /// Left out, it stays as it is.
    pub mqtt_tls: Option<String>,
    /// Left out, it stays; empty removes it.
    pub mqtt_ca: Option<String>,
}

/// The certificates in a PEM text.
pub fn pem_certs(pem: &str) -> Result<Vec<rustls::pki_types::CertificateDer<'static>>, String> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let certs: Vec<_> = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("that certificate can't be read: {e}"))?;
    if certs.is_empty() {
        return Err(
            "paste the certificate as PEM, starting with -----BEGIN CERTIFICATE-----".into(),
        );
    }
    Ok(certs)
}

pub fn integrations(r: ServerRow, mqtt_status: String, secrets_unreadable: usize) -> Integrations {
    Integrations {
        secrets_encrypted: crate::secrets::enabled(),
        secrets_unreadable,
        mqtt_tls: r.mqtt_tls,
        mqtt_ca: r.mqtt_ca,
        smtp_password_set: r.smtp_password.as_deref().is_some_and(|p| !p.is_empty()),
        mqtt_password_set: r.mqtt_password.as_deref().is_some_and(|p| !p.is_empty()),
        smtp_host: r.smtp_host,
        smtp_port: r.smtp_port,
        smtp_security: r.smtp_security,
        smtp_username: r.smtp_username,
        smtp_from: r.smtp_from,
        mqtt_enabled: r.mqtt_enabled,
        mqtt_host: r.mqtt_host,
        mqtt_port: r.mqtt_port,
        mqtt_username: r.mqtt_username,
        mqtt_prefix: r.mqtt_prefix,
        mqtt_status,
    }
}

pub async fn save_server(pool: &Db, input: SaveIntegrations) -> AppResult<ServerRow> {
    let old = server(pool).await?;
    let host_ok = |h: &Option<String>| {
        h.as_deref()
            .is_none_or(|h| h.len() <= 255 && !h.contains(['/', ' ', '@']))
    };
    let smtp_host = text(input.smtp_host);
    let mqtt_host = text(input.mqtt_host);
    if !host_ok(&smtp_host) || !host_ok(&mqtt_host) {
        return Err(AppError::BadRequest(
            "give a host name or address, without http://".into(),
        ));
    }
    for p in [input.smtp_port, input.mqtt_port].into_iter().flatten() {
        if !(1..=65535).contains(&p) {
            return Err(AppError::BadRequest("a port is 1 to 65535".into()));
        }
    }
    let smtp_security = input
        .smtp_security
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "starttls".into());
    if !["starttls", "tls", "none"].contains(&smtp_security.as_str()) {
        return Err(AppError::BadRequest(
            "pick starttls, tls or none for the mail server".into(),
        ));
    }
    let smtp_from = text(input.smtp_from);
    if smtp_from
        .as_deref()
        .is_some_and(|f| f.parse::<lettre::message::Mailbox>().is_err())
    {
        return Err(AppError::BadRequest(
            "give the sender as an address, like rollcall@example.com".into(),
        ));
    }
    if smtp_host.is_some() && smtp_from.is_none() {
        return Err(AppError::BadRequest(
            "give the address email is sent from".into(),
        ));
    }
    if input.mqtt_enabled && mqtt_host.is_none() {
        return Err(AppError::BadRequest("give the MQTT broker's host".into()));
    }
    let prefix = text(input.mqtt_prefix).unwrap_or_else(|| "homeassistant".into());
    if prefix.len() > 100 || prefix.contains(['#', '+', ' ']) {
        return Err(AppError::BadRequest(
            "the discovery prefix is a plain MQTT topic, like homeassistant".into(),
        ));
    }
    let mqtt_tls = match input.mqtt_tls.map(|t| t.trim().to_ascii_lowercase()) {
        None => old.mqtt_tls,
        Some(t) if ["off", "on", "insecure"].contains(&t.as_str()) => t,
        Some(_) => {
            return Err(AppError::BadRequest(
                "pick off, on or insecure for TLS to the MQTT broker".into(),
            ));
        }
    };
    let mqtt_ca = match input.mqtt_ca {
        None => old.mqtt_ca,
        Some(pem) => text(Some(pem)),
    };
    if let Some(pem) = &mqtt_ca {
        if pem.len() > 64 * 1024 {
            return Err(AppError::BadRequest(
                "that certificate is longer than it can be".into(),
            ));
        }
        pem_certs(pem).map_err(AppError::BadRequest)?;
    }
    let keep = |new: Option<String>, old: Option<String>| match new {
        None => old,
        Some(p) => Some(p).filter(|p| !p.is_empty()),
    };
    let row = ServerRow {
        mqtt_tls,
        mqtt_ca,
        smtp_password: keep(input.smtp_password, old.smtp_password),
        mqtt_password: keep(input.mqtt_password, old.mqtt_password),
        smtp_host,
        smtp_port: input.smtp_port,
        smtp_security,
        smtp_username: text(input.smtp_username),
        smtp_from,
        mqtt_enabled: input.mqtt_enabled,
        mqtt_host,
        mqtt_port: input.mqtt_port,
        mqtt_username: text(input.mqtt_username),
        mqtt_prefix: prefix,
    };
    pool.run(
        q(r#"
        UPDATE app_settings
        SET smtp_host = $1, smtp_port = $2, smtp_security = $3, smtp_username = $4,
            smtp_password = $5, smtp_from = $6, mqtt_enabled = $7, mqtt_host = $8,
            mqtt_port = $9, mqtt_username = $10, mqtt_password = $11, mqtt_prefix = $12,
            updated_at = $13, mqtt_tls = $14, mqtt_ca = $15
        "#)
        .bind(row.smtp_host.clone())
        .bind(row.smtp_port)
        .bind(row.smtp_security.clone())
        .bind(row.smtp_username.clone())
        .bind(crate::secrets::seal_opt(row.smtp_password.clone()))
        .bind(row.smtp_from.clone())
        .bind(row.mqtt_enabled)
        .bind(row.mqtt_host.clone())
        .bind(row.mqtt_port)
        .bind(row.mqtt_username.clone())
        .bind(crate::secrets::seal_opt(row.mqtt_password.clone()))
        .bind(row.mqtt_prefix.clone())
        .bind(now())
        .bind(row.mqtt_tls.clone())
        .bind(row.mqtt_ca.clone()),
    )
    .await?;
    Ok(row)
}

// --- What the extra events are read from --------------------------------

/// A print a printer reported since `since`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RecentPrint {
    pub id: Uuid,
    pub name: String,
    pub outcome: crate::models::PrintOutcome,
    pub printer_name: Option<String>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub grams: Option<rust_decimal::Decimal>,
}

/// The prints an account's printers finished or stopped since `since`.
pub async fn recent_prints(
    pool: &Db,
    owner: Uuid,
    since: DateTime<Utc>,
) -> AppResult<Vec<RecentPrint>> {
    Ok(pool
        .all(
            q(r#"
            SELECT p.id, p.name, p.outcome, pr.name AS printer_name,
                   (SELECT sum(ps.grams) FROM print_slots ps WHERE ps.print_id = p.id) AS grams
            FROM prints p
            LEFT JOIN printers pr ON pr.id = p.printer_id
            WHERE p.owner_id = $1 AND p.printer_id IS NOT NULL AND NOT p.awaiting_print
              AND p.created_at >= $2
            ORDER BY p.created_at, p.id
            "#)
            .bind(owner)
            .bind(since),
        )
        .await?)
}

/// The reading an account is told about when a spool's humidity is over
/// it; None tells none.
pub async fn humidity_alert(pool: &Db, owner: Uuid) -> AppResult<Option<rust_decimal::Decimal>> {
    let row: Option<(crate::db::OptDec,)> = pool
        .opt(q("SELECT humidity_alert_pct FROM user_settings WHERE user_id = $1").bind(owner))
        .await?;
    Ok(row.and_then(|r| r.0.0))
}

/// The newest humidity reading since `since` of each of an account's spools.
pub async fn latest_humidity(
    pool: &Db,
    owner: Uuid,
    since: DateTime<Utc>,
) -> AppResult<std::collections::HashMap<Uuid, rust_decimal::Decimal>> {
    let rows: Vec<(Uuid, crate::db::Dec)> = pool
        .all(
            q(r#"
            SELECT h.spool_id, h.humidity_pct
            FROM humidity_readings h
            JOIN spools s ON s.id = h.spool_id
            WHERE s.owner_id = $1 AND h.measured_at >= $2
            ORDER BY h.measured_at, h.id
            "#)
            .bind(owner)
            .bind(since),
        )
        .await?;
    // In time order, so the last of each spool stays.
    Ok(rows.into_iter().map(|(id, pct)| (id, pct.0)).collect())
}

/// How long each of an account's spools that are drying takes to dry, in
/// minutes, from its filament or else its material; the ones without a
/// time are left out.
pub async fn drying_minutes(
    pool: &Db,
    owner: Uuid,
) -> AppResult<std::collections::HashMap<Uuid, i64>> {
    let rows: Vec<(Uuid, Option<i32>)> = pool
        .all(
            q(r#"
            SELECT s.id, coalesce(f.drying_time_min, m.default_drying_time_min)
            FROM spools s
            JOIN filaments f ON f.id = s.filament_id
            JOIN materials m ON m.id = f.material_id
            WHERE s.owner_id = $1 AND s.status = 'drying'
            "#)
            .bind(owner),
        )
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, min)| Some((id, i64::from(min?))))
        .collect())
}

/// How the backups stand, for telling admins.
#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct BackupState {
    pub last_backup_at: Option<DateTime<Utc>>,
    pub last_backup_error: Option<String>,
    pub last_backup_error_at: Option<DateTime<Utc>>,
}

pub async fn backup_state(pool: &Db) -> AppResult<BackupState> {
    Ok(pool
        .one(q(
            "SELECT last_backup_at, last_backup_error, last_backup_error_at FROM app_settings",
        ))
        .await?)
}

pub async fn is_admin(pool: &Db, user: Uuid) -> AppResult<bool> {
    Ok(pool
        .scalar_opt(q("SELECT is_admin FROM users WHERE id = $1").bind(user))
        .await?
        .unwrap_or(false))
}

/// An account's printers by id, with their names.
pub async fn printer_names(
    pool: &Db,
    owner: Uuid,
) -> AppResult<std::collections::HashMap<Uuid, String>> {
    let rows: Vec<(Uuid, String)> = pool
        .all(q("SELECT id, name FROM printers WHERE owner_id = $1").bind(owner))
        .await?;
    Ok(rows.into_iter().collect())
}

/// A spool used up since `since`, with what names it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EmptiedSpool {
    pub id: Uuid,
    pub label_code: Option<String>,
    pub brand_name: String,
    pub product_name: Option<String>,
    pub material_code: String,
    pub color_name: String,
}

/// An account's spools that were used up since `since`.
pub async fn emptied_spools(
    pool: &Db,
    owner: Uuid,
    since: DateTime<Utc>,
) -> AppResult<Vec<EmptiedSpool>> {
    Ok(pool
        .all(
            q(r#"
            SELECT s.id, s.label_code, b.name AS brand_name, f.product_name,
                   m.code AS material_code, f.color_name
            FROM spools s
            JOIN filaments f ON f.id = s.filament_id
            JOIN brands b ON b.id = f.brand_id
            JOIN materials m ON m.id = f.material_id
            WHERE s.owner_id = $1 AND s.status = 'empty' AND s.emptied_at >= $2
            ORDER BY s.emptied_at, s.id
            "#)
            .bind(owner)
            .bind(since),
        )
        .await?)
}
