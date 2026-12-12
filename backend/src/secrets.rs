//! Saved secrets at rest: printer access codes and API keys, notification
//! tokens, the mail server's and MQTT broker's passwords, and the AI key.
//!
//! Without `SECRET_KEY` they are stored as they were typed, as before. With
//! it, each is encrypted before it is written and decrypted when it is read,
//! and the ones already saved are encrypted when Rollcall starts.
//!
//! - The key: PBKDF2-HMAC-SHA256 over `SECRET_KEY`, 600,000 rounds, with a
//!   fixed salt (there is nowhere to keep a random one that a restore into
//!   an empty database would still have), to 32 bytes. So a long random
//!   `SECRET_KEY` is what keeps it safe: `openssl rand -base64 32`.
//! - The cipher: ChaCha20-Poly1305 (ring), a random 96-bit nonce for each
//!   value, stored as `enc:v1:` and the hex of nonce, ciphertext and tag.
//!
//! `SECRET_KEY_OLD` is the key before a change: what it can read is
//! encrypted again with the new key at startup, or, with no `SECRET_KEY`,
//! stored plain again.

use crate::db::{Db, q};
use anyhow::{Context, Result};
use ring::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    num::NonZeroU32,
    sync::{Arc, RwLock},
};
use uuid::Uuid;

/// What an encrypted value starts with.
const PREFIX: &str = "enc:v1:";
const ROUNDS: u32 = 600_000;
const SALT: &[u8] = b"rollcall saved secrets v1";
/// Ties a value to this use of the key.
const AAD: &[u8] = b"rollcall:secret";
/// The shortest `SECRET_KEY` taken.
pub const MIN_KEY_CHARS: usize = 16;

/// The columns that hold a secret: table, the column that names the row
/// (none for the one row of `app_settings`), and the column.
pub const COLUMNS: &[(&str, Option<&str>, &str)] = &[
    ("app_settings", None, "ai_api_key"),
    ("app_settings", None, "smtp_password"),
    ("app_settings", None, "mqtt_password"),
    ("app_settings", None, "backup_password"),
    ("app_settings", None, "backup_remote_secret_key"),
    ("notification_channels", Some("id"), "token"),
    ("printer_connections", Some("printer_id"), "secret"),
    ("etsy_accounts", Some("owner_id"), "shared_secret"),
    ("etsy_accounts", Some("owner_id"), "access_token"),
    ("etsy_accounts", Some("owner_id"), "refresh_token"),
];

/// A key that encrypts and decrypts saved secrets.
pub struct Key(LessSafeKey);

impl Key {
    /// From `SECRET_KEY`, as described at the top.
    pub fn derive(secret: &str) -> Result<Self> {
        anyhow::ensure!(
            secret.chars().count() >= MIN_KEY_CHARS,
            "SECRET_KEY is at least {MIN_KEY_CHARS} characters; make one with: openssl rand -base64 32"
        );
        let mut bytes = [0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            NonZeroU32::new(ROUNDS).expect("rounds"),
            SALT,
            secret.as_bytes(),
            &mut bytes,
        );
        Ok(Self::raw(&bytes))
    }

    /// From the 32 bytes themselves, for tests.
    pub fn raw(bytes: &[u8; 32]) -> Self {
        Self(LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, bytes).expect("a 32-byte key"),
        ))
    }

    pub fn seal(&self, plain: &str) -> String {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .expect("the system's random numbers");
        let mut data = plain.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(AAD),
                &mut data,
            )
            .expect("encrypting");
        let mut out = nonce.to_vec();
        out.extend_from_slice(&data);
        format!("{PREFIX}{}", hex(&out))
    }

    /// The secret an encrypted value holds; None when this key can't read it.
    pub fn open(&self, stored: &str) -> Option<String> {
        let mut data = unhex(stored.strip_prefix(PREFIX)?)?;
        if data.len() < NONCE_LEN {
            return None;
        }
        let rest = data.split_off(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(&data).ok()?;
        let mut rest = rest;
        let plain = self
            .0
            .open_in_place(nonce, Aad::from(AAD), &mut rest)
            .ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[derive(Default)]
struct Keys {
    now: Option<Arc<Key>>,
    old: Option<Arc<Key>>,
}

static KEYS: RwLock<Keys> = RwLock::new(Keys {
    now: None,
    old: None,
});

tokio::task_local! {
    /// Keys for one task instead of the process's (`scoped`).
    static SCOPED: (Option<Arc<Key>>, Option<Arc<Key>>);
}

fn keys() -> (Option<Arc<Key>>, Option<Arc<Key>>) {
    if let Ok(scoped) = SCOPED.try_with(Clone::clone) {
        return scoped;
    }
    KEYS.read()
        .map(|k| (k.now.clone(), k.old.clone()))
        .unwrap_or_default()
}

/// Runs `work` with these keys instead of the process's, in this task
/// only. For tests, which run side by side in one process and mustn't
/// change each other's keys.
#[doc(hidden)]
pub async fn scoped<F: Future>(now: Option<Key>, old: Option<Key>, work: F) -> F::Output {
    SCOPED
        .scope((now.map(Arc::new), old.map(Arc::new)), work)
        .await
}

/// Sets the keys for this process: `now` encrypts what is saved from here
/// on, `old` only reads.
pub fn install(now: Option<Key>, old: Option<Key>) {
    if let Ok(mut k) = KEYS.write() {
        k.now = now.map(Arc::new);
        k.old = old.map(Arc::new);
    }
}

/// Reads `SECRET_KEY` and `SECRET_KEY_OLD` (or the files `..._FILE` name).
pub fn install_from_env() -> Result<()> {
    let read = |name: &str| -> Result<Option<Key>> {
        match crate::config::var(name)?.filter(|k| !k.trim().is_empty()) {
            Some(k) => Ok(Some(
                Key::derive(k.trim()).with_context(|| format!("reading {name}"))?,
            )),
            None => Ok(None),
        }
    };
    install(read("SECRET_KEY")?, read("SECRET_KEY_OLD")?);
    Ok(())
}

/// Whether saved secrets are encrypted.
pub fn enabled() -> bool {
    keys().0.is_some()
}

pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(PREFIX)
}

/// A secret as it is stored: encrypted with `SECRET_KEY`, or as it is
/// without one.
pub fn seal(plain: &str) -> String {
    match keys().0 {
        Some(k) if !plain.is_empty() => k.seal(plain),
        _ => plain.to_string(),
    }
}

pub fn seal_opt(plain: Option<String>) -> Option<String> {
    plain.map(|p| seal(&p))
}

/// A stored secret, readable. None when it's encrypted and no key here
/// reads it: `SECRET_KEY` is missing, or isn't the one it was saved with.
pub fn open(stored: &str) -> Option<String> {
    if !is_sealed(stored) {
        return Some(stored.to_string());
    }
    let (now, old) = keys();
    now.and_then(|k| k.open(stored))
        .or_else(|| old.and_then(|k| k.open(stored)))
}

pub fn open_opt(stored: Option<String>) -> Option<String> {
    stored.and_then(|s| open(&s))
}

/// Whether a backup's or the database's encrypted value can be read here.
pub fn readable(stored: &str) -> bool {
    open(stored).is_some()
}

/// How the saved secrets stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    /// Encrypted (or encrypted again, or stored plain again) just now.
    pub changed: usize,
    /// Encrypted with a key that isn't here.
    pub unreadable: usize,
}

async fn stored(
    pool: &Db,
    table: &str,
    id: Option<&str>,
    column: &str,
) -> Result<Vec<(Option<Uuid>, String)>> {
    Ok(match id {
        Some(id) => pool
            .all::<(Uuid, String)>(q(format!(
                "SELECT {id}, {column} FROM {table} WHERE {column} IS NOT NULL"
            )))
            .await?
            .into_iter()
            .map(|(id, v)| (Some(id), v))
            .collect(),
        None => pool
            .column::<String>(q(format!(
                "SELECT {column} FROM {table} WHERE {column} IS NOT NULL"
            )))
            .await?
            .into_iter()
            .map(|v| (None, v))
            .collect(),
    })
}

/// Brings the saved secrets in line with the keys, at startup and after a
/// restore: with `SECRET_KEY`, the plain ones are encrypted and the ones
/// only `SECRET_KEY_OLD` reads are encrypted again; without it, the ones
/// `SECRET_KEY_OLD` reads are stored plain. Counts the ones no key reads.
pub async fn migrate(pool: &Db) -> Result<Report> {
    let (now, old) = keys();
    let mut report = Report::default();
    for (table, id, column) in COLUMNS {
        for (row, value) in stored(pool, table, *id, column).await? {
            if value.is_empty() {
                continue;
            }
            let new = if is_sealed(&value) {
                if now.as_ref().is_some_and(|k| k.open(&value).is_some()) {
                    continue;
                }
                match old.as_ref().and_then(|k| k.open(&value)) {
                    Some(plain) => match &now {
                        Some(k) => k.seal(&plain),
                        None => plain,
                    },
                    None => {
                        report.unreadable += 1;
                        continue;
                    }
                }
            } else {
                match &now {
                    Some(k) => k.seal(&value),
                    None => continue,
                }
            };
            let sql = match id {
                Some(id) => format!("UPDATE {table} SET {column} = $1 WHERE {id} = $2"),
                None => format!("UPDATE {table} SET {column} = $1"),
            };
            let mut query = q(sql).bind(new);
            if let Some(row) = row {
                query = query.bind(row);
            }
            pool.run(query).await?;
            report.changed += 1;
        }
    }
    Ok(report)
}

/// How many saved secrets no key here reads.
pub async fn unreadable(pool: &Db) -> Result<usize> {
    let mut n = 0;
    for (table, id, column) in COLUMNS {
        for (_, value) in stored(pool, table, *id, column).await? {
            if is_sealed(&value) && !readable(&value) {
                n += 1;
            }
        }
    }
    Ok(n)
}

/// `migrate`, with what it found in the log.
pub async fn migrate_and_log(pool: &Db) {
    match migrate(pool).await {
        Ok(r) => {
            if r.changed > 0 {
                tracing::info!(
                    "saved secrets: {} {}",
                    r.changed,
                    if enabled() {
                        "encrypted with SECRET_KEY"
                    } else {
                        "stored plain again (no SECRET_KEY)"
                    }
                );
            }
            if r.unreadable > 0 {
                tracing::error!(
                    "{} saved secrets (printer access codes, notification tokens or passwords) \
                     are encrypted with a SECRET_KEY that isn't the one set now. Set that key \
                     again (or as SECRET_KEY_OLD), or enter them again in Settings.",
                    r.unreadable
                );
            }
        }
        Err(e) => tracing::error!("saved secrets: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_comes_back_with_its_key_only() {
        let key = Key::raw(&[7; 32]);
        let sealed = key.seal("bblp access code 12345678");
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains("12345678"));
        assert_eq!(
            key.open(&sealed).as_deref(),
            Some("bblp access code 12345678")
        );
        // Each has its own nonce.
        assert_ne!(sealed, key.seal("bblp access code 12345678"));
        // Another key, or a changed value, reads nothing.
        assert_eq!(Key::raw(&[8; 32]).open(&sealed), None);
        let mut broken = sealed.clone();
        let last = broken.pop().unwrap();
        broken.push(if last == '0' { '1' } else { '0' });
        assert_eq!(key.open(&broken), None);
        assert_eq!(key.open("enc:v1:zz"), None);
        assert_eq!(key.open("enc:v1:"), None);
        assert_eq!(key.open("plain"), None);
    }

    #[test]
    fn the_key_comes_from_the_setting() {
        assert!(Key::derive("short").is_err());
        let a = Key::derive("correct horse battery staple").unwrap();
        let b = Key::derive("correct horse battery staple").unwrap();
        let c = Key::derive("correct horse battery stapler").unwrap();
        let sealed = a.seal("s3cret");
        assert_eq!(b.open(&sealed).as_deref(), Some("s3cret"));
        assert_eq!(c.open(&sealed), None);
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
        assert_eq!(unhex("00ff10"), Some(vec![0, 255, 16]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
    }
}
