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
    "passcode",
    "bearer",
    "jwt",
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
    if [
        "accesscode",
        "apikey",
        "authtoken",
        "accesstoken",
        // S3's answers to a request it couldn't verify.
        "stringtosign",
        "canonicalrequest",
    ]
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
        return unparsed_url(text);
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

fn secret_query(name: &str) -> bool {
    is_secret_name(name) || SECRET_QUERY.contains(&name.to_ascii_lowercase().as_str())
}

static USERINFO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"//[^/@\s?#]*@").expect("regex"));

/// An address `Url` won't read (a port out of range, say): its user name
/// and password and secret query values hidden all the same.
fn unparsed_url(text: &str) -> String {
    let text = USERINFO.replace(text, format!("//{HIDDEN}@"));
    let Some((base, query)) = text.split_once('?') else {
        return text.into_owned();
    };
    let query: Vec<String> = query
        .split('&')
        .map(|part| match part.split_once('=') {
            Some((k, _)) if secret_query(&percent_decoded(k)) => format!("{k}={HIDDEN}"),
            _ => part.to_string(),
        })
        .collect();
    format!("{base}?{}", query.join("&"))
}

/// Where a notification goes, for the log: only its scheme, host and
/// port. Webhooks of every kind (Mattermost's, Home Assistant's, Zapier's,
/// a self-hosted ntfy topic) keep their secret in the path or the query,
/// so both are hidden whatever the host.
pub fn origin(text: &str) -> String {
    let Ok(u) = url::Url::parse(text.trim()) else {
        return HIDDEN.into();
    };
    let Some(host) = u.host_str() else {
        return HIDDEN.into();
    };
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    let rest = if u.path() != "/" || u.query().is_some() {
        HIDDEN
    } else {
        ""
    };
    format!("{}://{host}{port}/{rest}", u.scheme())
}

/// `api%5Fkey` as `api_key`, to judge a name written in a URL's form.
fn percent_decoded(name: &str) -> String {
    url::form_urlencoded::parse(format!("n={name}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| name.to_string())
}

/// A copy of a JSON value with secret fields hidden and URLs in strings
/// cleaned, at any depth.
pub fn hide_json(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            // `{"name": "password", "value": "..."}`: the value is named by
            // the field beside it.
            let named_secret = ["name", "key", "field"].iter().any(|n| {
                map.get(*n)
                    .and_then(Value::as_str)
                    .is_some_and(is_secret_name)
            });
            Value::Object(
                map.iter()
                    .map(|(k, v)| {
                        let named = named_secret && matches!(k.as_str(), "value" | "val");
                        // A secret-named object (`auth: {user, pass}`) is
                        // hidden whole; an empty one has nothing to hide.
                        let v = if (is_secret_name(k) || named) && !v.is_null() {
                            Value::String(HIDDEN.into())
                        } else {
                            hide_json(v)
                        };
                        (k.clone(), v)
                    })
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(hide_json).collect()),
        Value::String(s) => Value::String(text_uncapped(s)),
        other => other.clone(),
    }
}

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([Bb]earer|BEARER|Basic|BASIC)\s+[A-Za-z0-9._~+/=\-]{8,}").expect("regex")
});
// `name=value`, `name: value`, `"name": "value"` and `name='value'`
// where the name looks secret; the name is checked in code, after any
// %-escapes in it are read (`api%5Fkey`).
static PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(["']?)([A-Za-z][A-Za-z0-9_.\-%]*)(["']?\s*[:=]\s*)("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[^\s&,;"'}\]]+)"#,
    )
    .expect("regex")
});
// `<Password>value</Password>`; the two names are compared in code.
static ELEMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<([A-Za-z][\w:.\-]*)>([^<]*)</([A-Za-z][\w:.\-]*)>").expect("regex")
});
static URL_IN_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\b[a-z][a-z0-9+.\-]*://[^\s"'<>]+"#).expect("regex"));

fn text_uncapped(s: &str) -> String {
    let s = URL_IN_TEXT.replace_all(s, |c: &regex::Captures| url(&c[0]));
    let s = BEARER.replace_all(&s, |c: &regex::Captures| format!("{} {HIDDEN}", &c[1]));
    let s = ELEMENT.replace_all(&s, |c: &regex::Captures| {
        if c[1] == c[3] && is_secret_name(&c[1]) {
            format!("<{}>{HIDDEN}</{}>", &c[1], &c[3])
        } else {
            c[0].to_string()
        }
    });
    PAIR.replace_all(&s, |c: &regex::Captures| {
        if is_secret_name(&percent_decoded(&c[2])) {
            let value = match c[4].chars().next() {
                Some(q @ ('"' | '\'')) => format!("{q}{HIDDEN}{q}"),
                _ => HIDDEN.to_string(),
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
    fn a_notification_address_shows_only_its_host() {
        for (given, shown) in [
            (
                "https://chat.example.com/hooks/abc123/tok",
                "https://chat.example.com/***",
            ),
            (
                "https://ha.local:8123/api/webhook/secret-id",
                "https://ha.local:8123/***",
            ),
            (
                "https://hooks.zapier.com/hooks/catch/1/2/",
                "https://hooks.zapier.com/***",
            ),
            (
                "https://ntfy.example.org/my-topic",
                "https://ntfy.example.org/***",
            ),
            (
                "https://u:p@n8n.example/webhook/x?token=y",
                "https://n8n.example/***",
            ),
            ("https://example.com/", "https://example.com/"),
            ("https://example.com", "https://example.com/"),
            ("not an address", HIDDEN),
        ] {
            assert_eq!(origin(given), shown, "{given}");
        }
    }

    #[test]
    fn quoted_xml_and_encoded_secrets_are_hidden() {
        assert_eq!(
            text("password='hunter2' user='bob'"),
            "password='***' user='bob'"
        );
        assert_eq!(
            text("<Error><Code>X</Code><Password>pw1</Password></Error>"),
            "<Error><Code>X</Code><Password>***</Password></Error>"
        );
        let s3 = text(
            "<AWSAccessKeyId>AKIA123</AWSAccessKeyId><StringToSign>AWS4 abc</StringToSign>\
             <SignatureProvided>f00d</SignatureProvided><RequestId>R1</RequestId>",
        );
        assert!(!s3.contains("AKIA123"), "{s3}");
        assert!(!s3.contains("AWS4 abc"), "{s3}");
        assert!(!s3.contains("f00d"), "{s3}");
        assert!(s3.contains("<RequestId>R1</RequestId>"), "{s3}");
        assert_eq!(text("api%5Fkey=abc&page=1"), "api%5Fkey=***&page=1");
        for name in ["passcode", "bearer", "jwt", "x_jwt"] {
            assert!(is_secret_name(name), "{name}");
        }
    }

    #[test]
    fn a_value_named_by_its_sibling_is_hidden() {
        let v = json!([
            {"name": "password", "value": "x1"},
            {"key": "api_key", "value": "x2"},
            {"field": "Token", "val": "x3"},
            {"name": "color", "value": "red"}
        ]);
        let out = hide_json(&v);
        assert_eq!(out[0]["value"], HIDDEN);
        assert_eq!(out[1]["value"], HIDDEN);
        assert_eq!(out[2]["val"], HIDDEN);
        assert_eq!(out[3]["value"], "red");
    }

    #[test]
    fn an_address_that_does_not_parse_still_loses_its_password() {
        let out = url("mqtt://user:pw@broker.local:99999/x?token=t");
        assert!(!out.contains("user:pw"), "{out}");
        assert!(out.contains("//***@broker.local"), "{out}");
        assert!(!out.contains("token=t"), "{out}");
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
