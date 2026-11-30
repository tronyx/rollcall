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

/// A place notifications go. `token` is never sent back.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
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
    /// `mobile_app_pixel`.
    pub target: Option<String>,
    pub on_low_stock: bool,
    pub on_print_pending: bool,
    pub on_drying_due: bool,
    pub enabled: bool,
    pub last_sent_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    /// A token is saved.
    #[sqlx(skip)]
    pub token_set: bool,
}

/// `POST` and `PUT /api/notifications/channels`.
#[derive(Debug, Clone, Deserialize)]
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
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

const COLUMNS: &str = "id, owner_id, kind, name, url, token, target, on_low_stock, \
    on_print_pending, on_drying_due, enabled, last_sent_at, last_error, created_at";

fn finish(mut c: Channel) -> Channel {
    c.token_set = c.token.as_deref().is_some_and(|t| !t.is_empty());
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

/// Checks the input; `old_token` is the saved token, kept when none is sent.
fn clean(input: SaveChannel, old_token: Option<String>) -> AppResult<SaveChannel> {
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
    match kind.as_str() {
        "ntfy" if !http_url(url.as_deref()) => {
            return Err(AppError::BadRequest(
                "give the topic's address, like https://ntfy.sh/my-rollcall".into(),
            ));
        }
        "webhook" if !http_url(url.as_deref()) => {
            return Err(AppError::BadRequest(
                "give the address to send to, starting with http:// or https://".into(),
            ));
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
        ..input
    })
}

pub async fn create(pool: &Db, me: Uuid, input: SaveChannel) -> AppResult<Channel> {
    let c = clean(input, None)?;
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO notification_channels
            (id, owner_id, kind, name, url, token, target, on_low_stock, on_print_pending,
             on_drying_due, enabled, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        "#)
        .bind(id)
        .bind(me)
        .bind(c.kind)
        .bind(c.name)
        .bind(c.url)
        .bind(c.token)
        .bind(c.target)
        .bind(c.on_low_stock)
        .bind(c.on_print_pending)
        .bind(c.on_drying_due)
        .bind(c.enabled)
        .bind(now()),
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
    let c = clean(input, keep)?;
    pool.run(
        q(r#"
        UPDATE notification_channels
        SET kind = $1, name = $2, url = $3, token = $4, target = $5, on_low_stock = $6,
            on_print_pending = $7, on_drying_due = $8, enabled = $9, last_error = NULL
        WHERE id = $10
        "#)
        .bind(c.kind)
        .bind(c.name)
        .bind(c.url)
        .bind(c.token)
        .bind(c.target)
        .bind(c.on_low_stock)
        .bind(c.on_print_pending)
        .bind(c.on_drying_due)
        .bind(c.enabled)
        .bind(id),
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
}

pub async fn server(pool: &Db) -> AppResult<ServerRow> {
    Ok(pool
        .one(q(r#"
        SELECT smtp_host, smtp_port, smtp_security, smtp_username, smtp_password, smtp_from,
               mqtt_enabled, mqtt_host, mqtt_port, mqtt_username, mqtt_password, mqtt_prefix
        FROM app_settings
        "#))
        .await?)
}

/// `GET /api/admin/integrations`: the mail server and MQTT broker, without
/// their passwords.
#[derive(Debug, Serialize)]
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
    /// The broker connection now: `off`, `connecting`, `connected`, or the error.
    pub mqtt_status: String,
}

/// `PUT /api/admin/integrations`. A password left out keeps the saved one;
/// empty removes it.
#[derive(Debug, Deserialize)]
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
}

pub fn integrations(r: ServerRow, mqtt_status: String) -> Integrations {
    Integrations {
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
    let keep = |new: Option<String>, old: Option<String>| match new {
        None => old,
        Some(p) => Some(p).filter(|p| !p.is_empty()),
    };
    let row = ServerRow {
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
            updated_at = $13
        "#)
        .bind(row.smtp_host.clone())
        .bind(row.smtp_port)
        .bind(row.smtp_security.clone())
        .bind(row.smtp_username.clone())
        .bind(row.smtp_password.clone())
        .bind(row.smtp_from.clone())
        .bind(row.mqtt_enabled)
        .bind(row.mqtt_host.clone())
        .bind(row.mqtt_port)
        .bind(row.mqtt_username.clone())
        .bind(row.mqtt_password.clone())
        .bind(row.mqtt_prefix.clone())
        .bind(now()),
    )
    .await?;
    Ok(row)
}
