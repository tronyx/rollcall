//! What goes into Verbose (trace) messages that carry what a printer or
//! another service sent: passwords, tokens, access codes and the like are
//! replaced with `***`, and a long payload is cut short.
//!
//! Tracing only works out a message's fields when its level is on, so
//! `tracing::trace!(payload = %mask::json(&v))` costs nothing at Normal or
//! Debug.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// The most of a payload that goes in one message.
pub const MAX_BYTES: usize = 4096;
/// What a hidden value is replaced with.
pub const HIDDEN: &str = "***";

/// Words in a field name that mark its value as secret. A name is split
/// into words at anything that isn't a letter or digit and where a
/// lower-case letter meets a capital (`accessCode`, `api_key`, `X-Auth`).
const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "pass",
    "passphrase",
    "token",
    "secret",
    "apikey",
    "authorization",
    "auth",
    "cookie",
    "key",
    "credential",
    "credentials",
    "signature",
    "sig",
    "otp",
    "pin",
    "session",
];

/// Word pairs that are secret together but not apart (`access_code`, but
/// not `error_code` or `access_time`).
const SECRET_PAIRS: &[(&str, &str)] = &[
    ("access", "code"),
    ("api", "key"),
    ("auth", "code"),
    ("client", "secret"),
    ("refresh", "token"),
    ("private", "key"),
];

/// Query parameters whose values are hidden in a URL, as well as any whose
/// name looks secret by the rules above.
const SECRET_QUERY: &[&str] = &["code", "state", "sig", "signature", "key", "token"];

fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut last_lower = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            last_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && last_lower && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        last_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Whether a field (a JSON key, a header, a form field) holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let w = words(name);
    if w.iter().any(|x| SECRET_WORDS.contains(&x.as_str())) {
        return true;
    }
    let joined = w.concat();
    if ["accesscode", "apikey", "authtoken", "accesstoken"]
        .iter()
        .any(|s| joined.contains(s))
    {
        return true;
    }
    SECRET_PAIRS
        .iter()
        .any(|(a, b)| w.windows(2).any(|p| p[0] == *a && p[1] == *b))
}

/// Hosts whose webhook address carries its secret in the path.
fn webhook_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    [
        "discord.com",
        "discordapp.com",
        "hooks.slack.com",
        "ntfy.sh",
        "api.telegram.org",
        "maker.ifttt.com",
        "outlook.office.com",
        "webhook.office.com",
        "api.pushover.net",
    ]
    .iter()
    .any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// A URL with its user name and password, secret query values and, for
/// webhook services that keep the secret in the path, its path hidden.
/// Text that isn't a URL comes back unchanged.
pub fn url(text: &str) -> String {
    let Ok(mut u) = url::Url::parse(text) else {
        return text.to_string();
    };
    if u.cannot_be_a_base() {
        return text.to_string();
    }
    if !u.username().is_empty() || u.password().is_some() {
        let _ = u.set_username(HIDDEN);
        let _ = u.set_password(None);
    }
    if u.query().is_some() {
        let pairs: Vec<(String, String)> = u
            .query_pairs()
            .map(|(k, v)| {
                let hide =
                    is_secret_name(&k) || SECRET_QUERY.contains(&k.to_ascii_lowercase().as_str());
                (
                    k.into_owned(),
                    if hide {
                        HIDDEN.to_string()
                    } else {
                        v.into_owned()
                    },
                )
            })
            .collect();
        u.query_pairs_mut().clear().extend_pairs(pairs);
    }
    if u.host_str().is_some_and(webhook_host) && u.path() != "/" {
        u.set_path("/***");
    }
    // `Url` escapes the asterisks it was given; show them as typed.
    u.to_string().replace("%2A%2A%2A", HIDDEN)
}

/// A copy of a JSON value with secret fields hidden and URLs in strings
/// cleaned, at any depth.
pub fn hide_json(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    // A secret-named object (`auth: {user, pass}`) is
                    // hidden whole; an empty one has nothing to hide.
                    let v = if is_secret_name(k) && !v.is_null() {
                        Value::String(HIDDEN.into())
                    } else {
                        hide_json(v)
                    };
                    (k.clone(), v)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(hide_json).collect()),
        Value::String(s) => Value::String(text_uncapped(s)),
        other => other.clone(),
    }
}

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([Bb]earer|BEARER|Basic|BASIC)\s+[A-Za-z0-9._~+/=\-]{8,}").expect("regex")
});
// `name=value`, `name: value` and `"name": "value"` where the name looks
// secret; the name is checked in code.
static PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)("?)([A-Za-z][A-Za-z0-9_.\-]*)("?\s*[:=]\s*)("([^"\\]|\\.)*"|[^\s&,;"'}\]]+)"#,
    )
    .expect("regex")
});
static URL_IN_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\b[a-z][a-z0-9+.\-]*://[^\s"'<>]+"#).expect("regex"));

fn text_uncapped(s: &str) -> String {
    let s = URL_IN_TEXT.replace_all(s, |c: &regex::Captures| url(&c[0]));
    let s = BEARER.replace_all(&s, |c: &regex::Captures| format!("{} {HIDDEN}", &c[1]));
    PAIR.replace_all(&s, |c: &regex::Captures| {
        if is_secret_name(&c[2]) {
            let quoted = c[4].starts_with('"');
            let value = if quoted {
                format!("\"{HIDDEN}\"")
            } else {
                HIDDEN.to_string()
            };
            format!("{}{}{}{}", &c[1], &c[2], &c[3], value)
        } else {
            c[0].to_string()
        }
    })
    .into_owned()
}

/// Cuts text to [`MAX_BYTES`], at a character boundary, saying how much
/// was left out.
pub fn cap(s: &str) -> String {
    if s.len() <= MAX_BYTES {
        return s.to_string();
    }
    let mut end = MAX_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… ({} more bytes)", &s[..end], s.len() - end)
}

/// A JSON value for the log: secrets hidden, then cut short.
pub fn json(v: &Value) -> String {
    cap(&hide_json(v).to_string())
}

/// Text for the log (a header, an error, a body that isn't JSON): secret
/// `name=value` pairs, `Bearer` tokens and URL secrets hidden, then cut
/// short.
pub fn text(s: &str) -> String {
    cap(&text_uncapped(s))
}

/// Whatever was received: JSON if it parses, text otherwise.
pub fn bytes(b: &[u8]) -> String {
    match serde_json::from_slice::<Value>(b) {
        Ok(v) => json(&v),
        Err(_) => text(&String::from_utf8_lossy(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_names_are_found_by_their_words() {
        for name in [
            "password",
            "Password",
            "user_password",
            "passwd",
            "token",
            "accessToken",
            "access_token",
            "refresh_token",
            "api_key",
            "apiKey",
            "X-Api-Key",
            "apikey",
            "access_code",
            "accessCode",
            "Authorization",
            "X-Auth-Token",
            "cookie",
            "Set-Cookie",
            "client_secret",
            "key",
            "spool_key",
            "webhook_secret",
            "signature",
            "X-Amz-Signature",
            "session",
        ] {
            assert!(is_secret_name(name), "{name}");
        }
        for name in [
            "keys",
            "error_code",
            "print_error",
            "gcode_state",
            "gcode_file",
            "hms",
            "nozzle_temper",
            "tray_info_idx",
            "author",
            "passed",
            "access_time",
            "spool_id",
            "serial",
            "sequence_id",
            "monkey",
        ] {
            assert!(!is_secret_name(name), "{name}");
        }
    }

    #[test]
    fn nested_objects_and_arrays_are_cleaned() {
        let v = json!({
            "name": "X1C",
            "auth": {"user": "bblp", "pass": "12345678"},
            "printers": [
                {"serial": "01S00A1B2C3", "access_code": "87654321"},
                {"serial": "01S00A1B2C4", "accessCode": 12345678}
            ],
            "token": null,
            "deep": {"deeper": [{"apiKey": "abc"}]}
        });
        let out = hide_json(&v);
        assert_eq!(out["name"], "X1C");
        assert_eq!(out["auth"], HIDDEN);
        assert_eq!(out["printers"][0]["serial"], "01S00A1B2C3");
        assert_eq!(out["printers"][0]["access_code"], HIDDEN);
        assert_eq!(out["printers"][1]["accessCode"], HIDDEN);
        // Nothing to hide in an empty value.
        assert!(out["token"].is_null());
        assert_eq!(out["deep"]["deeper"][0]["apiKey"], HIDDEN);
    }

    #[test]
    fn a_bambu_report_keeps_its_status_and_loses_its_secrets() {
        let v = json!({"print": {
            "command": "push_status",
            "gcode_state": "RUNNING",
            "mc_percent": 42,
            "subtask_name": "Benchy",
            "ams": {"ams": [{"id": "0", "tray": [{"id": "0", "tray_type": "PLA", "tray_color": "000000FF", "remain": 80, "tag_uid": "A1B2C3D4E5F60708", "tray_uuid": "0123456789ABCDEF"}]}]},
            "ipcam": {"rtsp_url": "rtsps://bblp:87654321@192.168.1.20:322/streaming/live/1"},
            "url": "https://cdn.example.com/x.3mf?Expires=1&Signature=abcdef&Key-Pair-Id=K1",
            "sequence_id": "123"
        }});
        let out = json(&v);
        assert!(out.contains("\"gcode_state\":\"RUNNING\""), "{out}");
        assert!(out.contains("\"tray_type\":\"PLA\""), "{out}");
        assert!(out.contains("Benchy"), "{out}");
        assert!(!out.contains("87654321"), "{out}");
        assert!(
            out.contains("rtsps://***@192.168.1.20:322/streaming/live/1"),
            "{out}"
        );
        assert!(!out.contains("abcdef"), "{out}");
        assert!(out.contains("Expires=1"), "{out}");
        assert!(!out.contains("K1"), "{out}");
    }

    #[test]
    fn a_moonraker_update_keeps_its_status_and_loses_its_secrets() {
        let v = json!({
            "jsonrpc": "2.0",
            "method": "notify_status_update",
            "params": [{
                "print_stats": {"state": "printing", "filename": "cube.gcode"},
                "extruder": {"temperature": 215.1},
                "webhooks": {"state": "ready"}
            }, 1234.5],
            "oneshot_token": "tok123",
            "api_key": "secretkey"
        });
        let out = json(&v);
        assert!(out.contains("\"state\":\"printing\""), "{out}");
        assert!(out.contains("cube.gcode"), "{out}");
        assert!(!out.contains("tok123"), "{out}");
        assert!(!out.contains("secretkey"), "{out}");
    }

    #[test]
    fn urls_lose_credentials_secret_queries_and_webhook_paths() {
        assert_eq!(
            url("https://user:pw@example.com/a?token=abc&page=2"),
            "https://***@example.com/a?token=***&page=2"
        );
        assert_eq!(
            url("https://discord.com/api/webhooks/123/SECRET"),
            "https://discord.com/***"
        );
        assert_eq!(
            url("https://hooks.slack.com/services/T/B/X"),
            "https://hooks.slack.com/***"
        );
        assert_eq!(
            url("https://ntfy.sh/my-private-topic"),
            "https://ntfy.sh/***"
        );
        assert_eq!(
            url("https://gotify.example.com/message?token=AbC"),
            "https://gotify.example.com/message?token=***"
        );
        assert_eq!(
            url("https://example.com/cb?code=xyz&state=s1&next=/home"),
            "https://example.com/cb?code=***&state=***&next=%2Fhome"
        );
        assert_eq!(
            url("http://192.168.1.5:7125/printer/info"),
            "http://192.168.1.5:7125/printer/info"
        );
        assert_eq!(url("not a url"), "not a url");
    }

    #[test]
    fn text_hides_pairs_headers_and_urls() {
        let t = text("Authorization: Bearer abcdef123456 sent to https://u:p@h.example/x?key=k1");
        assert!(!t.contains("abcdef123456"), "{t}");
        assert!(!t.contains("u:p@"), "{t}");
        assert!(!t.contains("k1"), "{t}");
        let t = text("password=hunter2&user=bob");
        assert_eq!(t, "password=***&user=bob");
        let t = text(r#"{"access_code": "12345678", "serial": "01S"}"#);
        assert!(!t.contains("12345678"), "{t}");
        assert!(t.contains("\"serial\": \"01S\""), "{t}");
        assert_eq!(text("error_code=5 at 10:30"), "error_code=5 at 10:30");
    }

    #[test]
    fn bytes_use_json_when_they_can() {
        let back: Value = serde_json::from_str(&bytes(br#"{"token":"x","a":1}"#)).unwrap();
        assert_eq!(back, json!({"token": "***", "a": 1}));
        assert_eq!(bytes(b"token=x"), "token=***");
        assert_eq!(bytes(&[0xff, b'a']), "\u{fffd}a");
    }

    #[test]
    fn long_payloads_are_cut_at_a_character() {
        let short = "a".repeat(MAX_BYTES);
        assert_eq!(cap(&short), short);
        let long = format!("{}é{}", "a".repeat(MAX_BYTES - 1), "b".repeat(10));
        let out = cap(&long);
        assert!(out.starts_with(&"a".repeat(MAX_BYTES - 1)));
        assert!(out.ends_with("… (12 more bytes)"), "{out}");
        let v = json!({"list": vec!["x"; 5000]});
        assert!(json(&v).contains("more bytes)"));
    }

    #[test]
    fn a_trace_payload_is_not_worked_out_when_trace_is_off() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn costly() -> String {
            CALLS.fetch_add(1, Ordering::SeqCst);
            "x".into()
        }
        let quiet = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(std::io::sink)
            .finish();
        tracing::subscriber::with_default(quiet, || {
            tracing::trace!(payload = %costly(), "sent");
        });
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        let loud = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::io::sink)
            .finish();
        tracing::subscriber::with_default(loud, || {
            tracing::trace!(payload = %costly(), "sent");
        });
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    }
}
