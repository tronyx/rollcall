//! Sending a message through a channel: ntfy, a webhook (signed or not),
//! email, and the test message.

use super::{Event, Message, Notifier};
use crate::{
    logging::mask,
    repo::notifications::{self, Channel},
};
use serde_json::json;

impl Notifier {
    /// Sends a test message; the error is the reason, in plain words.
    pub async fn test(&self, c: &Channel) -> Result<(), String> {
        let msg = Message {
            event: Event::Test,
            title: "Rollcall test".into(),
            items: Vec::new(),
            path: "/settings#notifications".into(),
        };
        let result = self.send(c, &msg).await;
        crate::metrics::notification(&c.kind, result.is_ok());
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

    pub(super) async fn send(&self, c: &Channel, msg: &Message) -> Result<(), String> {
        let result = self.send_now(c, msg).await;
        match &result {
            Ok(()) => tracing::debug!(
                "notifications: sent {} to {:?} ({})",
                msg.event.key(),
                c.name,
                c.kind
            ),
            Err(e) => tracing::debug!(
                "notifications: {} to {:?} ({}) failed: {}",
                msg.event.key(),
                c.name,
                c.kind,
                failure_note(&c.kind, e)
            ),
        }
        result
    }

    async fn send_now(&self, c: &Channel, msg: &Message) -> Result<(), String> {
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
                    .header("Tags", msg.event.tag())
                    .body(body);
                if let Some(l) = &link {
                    r = r.header("Click", l.as_str());
                }
                r
            }
            "webhook" => {
                let payload = webhook_payload(msg, &body, link.as_deref());
                let bytes = payload.to_string().into_bytes();
                let mut r = http
                    .post(c.url.as_deref().unwrap_or_default())
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .header("X-Rollcall-Event", msg.event.key());
                // Signed with the secret, which then isn't sent.
                if signs(c)
                    && let Some(secret) = c.token.as_deref().filter(|t| !t.is_empty())
                {
                    r = r.header("X-Rollcall-Signature", signature(secret, &bytes));
                }
                r.body(bytes)
            }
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
                let mut text = format!("*{}*\n{}", slack(&msg.title), slack(&body));
                if let Some(l) = &link {
                    text.push_str(&format!("\n<{l}|Open in Rollcall>"));
                }
                http.post(c.url.as_deref().unwrap_or_default())
                    .json(&json!({ "text": text }))
            }
            "discord" => {
                let mut embed = json!({
                    "title": discord(&msg.title),
                    "description": discord(&body),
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
                return crate::mail::send(
                    &server,
                    crate::mail::Mail {
                        to: c.target.clone().unwrap_or_default(),
                        subject: msg.title.clone(),
                        text,
                        ..Default::default()
                    },
                )
                .await;
            }
            other => return Err(format!("unknown kind {other}")),
        };
        // The others carry their token in the address or the body.
        let bearer = matches!(c.kind.as_str(), "ntfy" | "webhook" | "home_assistant") && !signs(c);
        let req = match c.token.as_deref().filter(|t| bearer && !t.is_empty()) {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        if tracing::enabled!(tracing::Level::TRACE)
            && let Some(built) = req.try_clone().and_then(|r| r.build().ok())
        {
            tracing::trace!(
                "notifications: {}",
                request_note(
                    &c.kind,
                    built.method().as_str(),
                    built.url().as_str(),
                    built.body().and_then(|b| b.as_bytes())
                )
            );
        }
        let res = req.send().await.map_err(|e| {
            if crate::net::is_hosted_refusal(&e) {
                // Refused before anything connected: the reason is all
                // there is.
                crate::net::HOSTED_ONLY.to_string()
            } else if e.is_timeout() {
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
}

/// Whether a webhook signs its body with the secret instead of sending it.
fn signs(c: &Channel) -> bool {
    c.kind == "webhook" && c.target.as_deref() == Some("hmac")
}

/// What a webhook is sent.
pub fn webhook_payload(msg: &Message, body: &str, link: Option<&str>) -> serde_json::Value {
    json!({
        "event": msg.event.key(),
        "title": msg.title,
        "message": body,
        "items": msg.items,
        "url": link,
        "sent_at": crate::db::now(),
    })
}

/// `sha256=` and the HMAC-SHA256 of `body` with `secret`, in hex: what a
/// signed webhook carries as `X-Rollcall-Signature`.
pub fn signature(secret: &str, body: &[u8]) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    format!(
        "sha256={}",
        crate::secrets::hex(ring::hmac::sign(&key, body).as_ref())
    )
}

/// Why a message didn't go, for the log. An email's reason can hold the
/// address it was for, so it's left out.
fn failure_note(kind: &str, why: &str) -> String {
    if kind == "email" {
        "(the reason is on the channel in Settings)".into()
    } else {
        mask::text(why)
    }
}

/// A request to a channel, for the log: where it went (the host only, as
/// a webhook keeps its secret in the path or query) and what it carried.
fn request_note(kind: &str, method: &str, url: &str, body: Option<&[u8]>) -> String {
    // Pushover's form carries the app token and the user's key.
    let sent = match (kind, body) {
        ("pushover", _) => "(a form with the app token and user key, not shown)".into(),
        (_, Some(b)) => mask::bytes(b),
        (_, None) => String::new(),
    };
    format!("{method} {} {sent}", mask::origin(url))
}

/// Text for Slack, which reads `<…>` as a link or a ping. Names in it can
/// come from outside, such as an Etsy buyer's.
fn slack(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Text for Discord, with nothing in it read as markup.
fn discord(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\*_~`|[]<>".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_outside_are_text_in_a_chat() {
        assert_eq!(
            slack("<!channel> A & B\nPat"),
            "&lt;!channel&gt; A &amp; B\nPat"
        );
        assert_eq!(
            discord("[Open](https://x.example) my_part *2*"),
            "\\[Open\\](https://x.example) my\\_part \\*2\\*"
        );
        assert_eq!(discord("PLA (R-0003), 12.5 g"), "PLA (R-0003), 12.5 g");
    }

    #[test]
    fn a_request_shows_the_host_and_a_masked_body() {
        let note = request_note(
            "slack",
            "POST",
            "https://chat.example.com/hooks/abc123",
            Some(br#"{"text":"Low on PLA","token":"t1"}"#),
        );
        assert!(
            note.starts_with("POST https://chat.example.com/*** "),
            "{note}"
        );
        assert!(note.contains("Low on PLA"), "{note}");
        assert!(!note.contains("abc123") && !note.contains("t1"), "{note}");
        let note = request_note(
            "pushover",
            "POST",
            "https://api.pushover.net/1/messages.json",
            Some(b"token=a&user=b"),
        );
        assert!(!note.contains("user=b"), "{note}");
    }

    #[test]
    fn an_email_failure_keeps_its_reason_out_of_the_log() {
        let why = "550 no such user: bob@example.com";
        assert!(!failure_note("email", why).contains("bob@example.com"));
        assert_eq!(
            failure_note("ntfy", "it answered 500 password=x"),
            "it answered 500 password=***"
        );
    }
}
