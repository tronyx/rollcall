//! Saved secrets at rest: printer access codes and API keys, notification
//! tokens, the mail server's and MQTT broker's passwords, and the AI key.
//!
//! With `SECRET_KEY`, each is encrypted before it is written and decrypted
//! when it is read, and the ones already saved are encrypted when Rollcall
//! starts. Without it, Rollcall makes a key of its own in the file
//! `SECRET_KEY_AUTO` names (the Docker image's is `/app/data/secret.key`)
//! and uses that. A key kept elsewhere protects more, as the file sits next
//! to the database; set as `SECRET_KEY`, it takes over: the made key reads
//! the secrets one last time as the old key. With neither, they are stored
//! as they were typed. If the made key's file goes missing while secrets
//! saved with it are in the database, no new key is made (see [`resolve`]).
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
    path::{Path, PathBuf},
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
    // For Slack, Discord and webhooks the address is the secret.
    ("notification_channels", Some("id"), "url"),
    ("printer_connections", Some("printer_id"), "secret"),
    ("etsy_accounts", Some("owner_id"), "shared_secret"),
    ("etsy_accounts", Some("owner_id"), "access_token"),
    ("etsy_accounts", Some("owner_id"), "refresh_token"),
    ("woo_accounts", Some("owner_id"), "consumer_secret"),
    ("stripe_accounts", Some("owner_id"), "secret_key"),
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

/// Where the key saved secrets are encrypted with comes from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum KeySource {
    /// None: they are stored as they were typed.
    #[default]
    None,
    /// `SECRET_KEY`.
    Env,
    /// The key Rollcall made itself, in this file (`SECRET_KEY_AUTO`).
    Generated(PathBuf),
    /// The key Rollcall made is missing from this file, and secrets saved
    /// with it are in the database: none is in use until the file is back,
    /// `SECRET_KEY_OLD` reads them, or they're entered again.
    Missing(PathBuf),
}

static SOURCE: RwLock<KeySource> = RwLock::new(KeySource::None);

/// Where the key in use came from.
pub fn source() -> KeySource {
    // Keys given for one task (`scoped`) count as `SECRET_KEY`.
    if let Ok((now, _)) = SCOPED.try_with(Clone::clone) {
        return if now.is_some() {
            KeySource::Env
        } else {
            KeySource::None
        };
    }
    SOURCE.read().map(|s| s.clone()).unwrap_or_default()
}

/// The keys to use, and where the one now came from: `SECRET_KEY` (`now`),
/// else the key in the file `generated`, made there when it's missing.
/// `SECRET_KEY_OLD` is the old key; without it, and with `SECRET_KEY` set,
/// a made key still in its file is, so secrets move over to `SECRET_KEY`.
/// `sealed` is the encrypted values saved in the database. When the file is
/// missing and some of them no key reads, the key that did is lost (a
/// container replaced with its data folder in an unnamed volume): a new
/// one would leave them unreadable for good, so none is made, and putting
/// the file back brings them back.
pub fn resolve(
    now: Option<&str>,
    old: Option<&str>,
    generated: Option<&Path>,
    sealed: &[String],
) -> Result<(Option<Key>, Option<Key>, KeySource)> {
    let derive =
        |name: &str, k: &str| Key::derive(k.trim()).with_context(|| format!("reading {name}"));
    let mut old = old.map(|k| derive("SECRET_KEY_OLD", k)).transpose()?;
    if let Some(now) = now {
        let now = derive("SECRET_KEY", now)?;
        if old.is_none()
            && let Some(file) = generated
            && let Some(made) = read_key_file(file)?
        {
            old = Some(Key::derive(&made).with_context(|| format!("reading {}", file.display()))?);
            tracing::info!(
                "SECRET_KEY takes over from the key Rollcall made in {0}: saved secrets move \
                 to SECRET_KEY. Keep {0} while you may restore a backup made before; then \
                 delete it",
                file.display()
            );
        }
        return Ok((Some(now), old, KeySource::Env));
    }
    let Some(file) = generated else {
        return Ok((None, old, KeySource::None));
    };
    let made = match read_key_file(file)? {
        Some(k) => k,
        None if lost(sealed, old.as_ref()) > 0 => {
            tracing::error!(
                "The key Rollcall made for saved secrets, {0}, is missing, and {1} saved \
                 secrets (printer access codes, notification tokens or passwords) were \
                 encrypted with it. No new key was made. Put the file back, from a copy of \
                 the data folder, and restart; or set what was in it as SECRET_KEY_OLD; or \
                 enter those secrets again in Settings. In Docker, give /app/data a volume \
                 of its own, so the key outlives the container.",
                file.display(),
                lost(sealed, old.as_ref()),
            );
            return Ok((None, old, KeySource::Missing(file.to_path_buf())));
        }
        None => match make_key_file(file) {
            Ok(k) => {
                tracing::info!(
                    "made a key for saved secrets in {}; keep it with your backups",
                    file.display()
                );
                k
            }
            Err(e) => {
                tracing::warn!(
                    "saved secrets stay unencrypted: could not make a key in {}: {e:#}",
                    file.display()
                );
                return Ok((None, old, KeySource::None));
            }
        },
    };
    let key = Key::derive(&made).with_context(|| format!("reading {}", file.display()))?;
    Ok((Some(key), old, KeySource::Generated(file.to_path_buf())))
}

/// How many of the encrypted values `sealed` no key here reads: there's no
/// key yet but `old`.
fn lost(sealed: &[String], old: Option<&Key>) -> usize {
    sealed
        .iter()
        .filter(|v| is_sealed(v) && old.is_none_or(|k| k.open(v).is_none()))
        .count()
}

/// The key in a key file, or None when there's no file. An empty one, or
/// one that can't be read, is an error: starting without it would leave
/// the secrets it encrypted unreadable.
fn read_key_file(file: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let key = text.trim();
            anyhow::ensure!(
                !key.is_empty(),
                "{} is empty; restore it from a backup, or delete it to make a new key",
                file.display()
            );
            Ok(Some(key.to_string()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", file.display())),
    }
}

/// Makes a key file: 32 random bytes as base64, readable by Rollcall's
/// user only. One made at the same moment by another Rollcall (a command
/// run next to the server) is read instead.
fn make_key_file(file: &Path) -> Result<String> {
    use base64::Engine;
    use std::io::Write;
    if let Some(dir) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("no random numbers"))?;
    let key = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(file) {
        Ok(mut f) => {
            f.write_all(format!("{key}\n").as_bytes())?;
            f.sync_all()?;
            Ok(key)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            read_key_file(file)?.context("another Rollcall is making the key file; start again")
        }
        Err(e) => Err(e.into()),
    }
}

/// Reads `SECRET_KEY` and `SECRET_KEY_OLD` (or the files `..._FILE` name),
/// and `SECRET_KEY_AUTO`, the file of the key Rollcall makes without them.
pub async fn install_from_env(pool: &Db) -> Result<()> {
    let read = |name: &str| -> Result<Option<String>> {
        Ok(crate::config::var(name)?.filter(|k| !k.trim().is_empty()))
    };
    let generated = read("SECRET_KEY_AUTO")?.map(|p| PathBuf::from(p.trim()));
    let mut sealed = Vec::new();
    for (table, id, column) in COLUMNS {
        sealed.extend(
            stored(pool, table, *id, column)
                .await?
                .into_iter()
                .map(|(_, v)| v)
                .filter(|v| is_sealed(v)),
        );
    }
    let (now, old, from) = resolve(
        read("SECRET_KEY")?.as_deref(),
        read("SECRET_KEY_OLD")?.as_deref(),
        generated.as_deref(),
        &sealed,
    )?;
    install(now, old);
    if let Ok(mut s) = SOURCE.write() {
        *s = from;
    }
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
                let how = match source() {
                    KeySource::Env => "encrypted with SECRET_KEY".to_string(),
                    KeySource::Generated(file) => {
                        format!("encrypted with the key in {}", file.display())
                    }
                    KeySource::None => "stored plain again (no SECRET_KEY)".to_string(),
                    KeySource::Missing(file) => {
                        format!("stored plain again ({} is missing)", file.display())
                    }
                };
                tracing::info!("saved secrets: {} {how}", r.changed);
            }
            // A missing key file was said already, with what to do.
            if r.unreadable > 0 && !matches!(source(), KeySource::Missing(_)) {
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

    /// A folder of its own under the system's temporary folder.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rollcall-{name}-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn without_secret_key_rollcall_makes_a_key_and_keeps_it() {
        let dir = scratch("key");
        // In a folder not made yet, as on a new volume.
        let file = dir.join("data").join("secret.key");
        let (now, old, source) = resolve(None, None, Some(&file), &[]).unwrap();
        assert_eq!(source, KeySource::Generated(file.clone()));
        assert!(old.is_none());
        let sealed = now.unwrap().seal("bblp access code");
        // A long random key, readable by Rollcall's user only.
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.trim().len() >= 43, "{text:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // The next start reads the same key.
        let (again, ..) = resolve(None, None, Some(&file), &[]).unwrap();
        assert_eq!(
            again.unwrap().open(&sealed).as_deref(),
            Some("bblp access code")
        );
        // It works as SECRET_KEY, too, to move it somewhere else.
        let moved = Key::derive(text.trim()).unwrap();
        assert_eq!(moved.open(&sealed).as_deref(), Some("bblp access code"));
        // SECRET_KEY_OLD still reads secrets from before.
        let old_key = "correct horse battery staple";
        let (_, old, _) = resolve(None, Some(old_key), Some(&file), &[]).unwrap();
        assert!(old.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The made key's file gone, with secrets saved with it in the
    /// database: no new key, until the file is back or the old key reads
    /// them. With none saved, a new one is made as on a first start.
    #[test]
    fn a_missing_key_file_is_not_replaced_while_secrets_need_it() {
        let dir = scratch("lost");
        let file = dir.join("secret.key");
        let (made, ..) = resolve(None, None, Some(&file), &[]).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let sealed = vec![made.unwrap().seal("bblp access code"), "plain".to_string()];
        std::fs::remove_file(&file).unwrap();

        let (now, old, source) = resolve(None, None, Some(&file), &sealed).unwrap();
        assert_eq!(source, KeySource::Missing(file.clone()));
        assert!(now.is_none() && old.is_none());
        assert!(!file.exists(), "a new key was made over the lost one");

        // What was in the file, as SECRET_KEY_OLD: a new key, and the old
        // one reads them, to be encrypted again.
        let (now, old, source) = resolve(None, Some(text.trim()), Some(&file), &sealed).unwrap();
        assert_eq!(source, KeySource::Generated(file.clone()));
        assert!(now.is_some());
        assert_eq!(
            old.unwrap().open(&sealed[0]).as_deref(),
            Some("bblp access code")
        );
        std::fs::remove_file(&file).unwrap();

        // The file put back: the secrets read again.
        std::fs::write(&file, &text).unwrap();
        let (now, _, source) = resolve(None, None, Some(&file), &sealed).unwrap();
        assert_eq!(source, KeySource::Generated(file.clone()));
        assert!(now.unwrap().open(&sealed[0]).is_some());
        std::fs::remove_file(&file).unwrap();

        // Nothing encrypted saved: a new key, as on a first start.
        let (_, _, source) = resolve(None, None, Some(&file), &sealed[1..]).unwrap();
        assert_eq!(source, KeySource::Generated(file.clone()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn secret_key_wins_and_takes_over_from_the_made_key() {
        let dir = scratch("takeover");
        let file = dir.join("secret.key");
        let (made, ..) = resolve(None, None, Some(&file), &[]).unwrap();
        let sealed = made.unwrap().seal("smtp password");
        let mine = "correct horse battery staple";
        let (now, old, source) = resolve(Some(mine), None, Some(&file), &[]).unwrap();
        assert_eq!(source, KeySource::Env);
        let now = now.unwrap();
        assert_eq!(now.open(&sealed), None);
        // The made key is the old one, so the next start moves the secrets
        // over to SECRET_KEY by itself.
        assert_eq!(old.unwrap().open(&sealed).as_deref(), Some("smtp password"));
        // SECRET_KEY_OLD, when given, is the old one instead.
        let (_, old, _) = resolve(
            Some(mine),
            Some("another long enough key"),
            Some(&file),
            &[],
        )
        .unwrap();
        assert_eq!(old.unwrap().open(&sealed), None);
        // SECRET_KEY makes no file.
        let other = dir.join("never.key");
        resolve(Some(mine), None, Some(&other), &[]).unwrap();
        assert!(!other.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn with_no_key_file_set_secrets_stay_plain() {
        let (now, old, source) = resolve(None, None, None, &[]).unwrap();
        assert!(now.is_none() && old.is_none());
        assert_eq!(source, KeySource::None);
    }

    #[test]
    fn a_key_file_that_is_empty_stops_rollcall() {
        let dir = scratch("empty");
        let file = dir.join("secret.key");
        std::fs::write(&file, "\n").unwrap();
        let e = resolve(None, None, Some(&file), &[]).err().unwrap();
        assert!(format!("{e:#}").contains("secret.key"), "{e:#}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
        assert_eq!(unhex("00ff10"), Some(vec![0, 255, 16]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
    }
}
