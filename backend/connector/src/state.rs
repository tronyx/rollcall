//! What the connector keeps between starts, in its data folder: `state.json`
//! (Rollcall's address, the connector's name, its list, what discovery
//! suggests, an extra certificate to trust, the page's password hash) and
//! `key` (the key Rollcall gave it when it was paired).
//!
//! Every write goes to a new file that then takes the old one's place, so a
//! stop in the middle leaves the old file whole. A `state.json` that can't
//! be read is an error that names the file: the connector never starts over
//! with an empty list on its own.

use crate::list::{Entry, Suggestion};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;
use uuid::Uuid;

/// The state file's name in the data folder.
pub const STATE_FILE: &str = "state.json";
/// The key file's name in the data folder.
pub const KEY_FILE: &str = "key";

/// What every key Rollcall gives a connector starts with.
const KEY_PREFIX: &str = "rch_";
/// How many hex characters follow it.
const KEY_HEX: usize = 64;

/// Whether `key` is written as a connector's key is: `rch_` and 64 lower-case
/// hex characters. Rollcall never looks up a key of another shape.
pub fn is_key(key: &str) -> bool {
    key.strip_prefix(KEY_PREFIX).is_some_and(|hex| {
        hex.len() == KEY_HEX && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// What `state.json` holds.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Rollcall's address, once the customer typed it.
    #[serde(default)]
    pub address: Option<String>,
    /// The connector's name, as its page shows it and as it tells Rollcall.
    #[serde(default)]
    pub name: String,
    /// The approved printers.
    #[serde(default)]
    pub list: Vec<Entry>,
    /// What discovery found that the customer hasn't decided on.
    #[serde(default)]
    pub suggestions: Vec<Suggestion>,
    /// A certificate the customer gave, trusted for Rollcall besides the
    /// public ones.
    #[serde(default)]
    pub trust_pem: Option<String>,
    /// The page's password, hashed.
    #[serde(default)]
    pub password_hash: Option<String>,
    /// The code that lets the password be set, hashed; gone once used.
    #[serde(default)]
    pub setup_code_hash: Option<String>,
    /// The computers that may hand over slices.
    #[serde(default)]
    pub computers: Vec<Computer>,
}

/// A computer whose slicer script may hand over slices.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: Uuid,
    pub name: String,
    /// The SHA-256 of its code, in hex.
    pub code_hash: String,
    pub added: DateTime<Utc>,
}

/// Why the connector's files couldn't be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("{} couldn't be {action}: {source}", path.display())]
    Io {
        path: PathBuf,
        action: &'static str,
        source: io::Error,
    },
    #[error(
        "{} isn't a state file this Rollcall Connector can read ({reason}). It isn't replaced by itself: put the right file back, or delete it to set the Rollcall Connector up again.",
        path.display()
    )]
    Corrupt { path: PathBuf, reason: String },
    #[error(
        "{} isn't a key this Rollcall Connector can read. Delete it, then pair again.",
        path.display()
    )]
    BadKey { path: PathBuf },
    #[error("The Rollcall Connector's key couldn't be {action}: {reason}")]
    KeyStore {
        action: &'static str,
        reason: String,
    },
}

/// Where the key Rollcall gave this connector is kept. It is a secret: no
/// error from here may have it in it.
pub trait KeyStore: Send + Sync {
    /// Where that is, for the log.
    fn place(&self) -> String;
    /// What is kept, or none when nothing is.
    fn get(&self) -> Result<Option<String>, StateError>;
    fn set(&self, key: &str) -> Result<(), StateError>;
    /// Removes the key. None there is no error.
    fn clear(&self) -> Result<(), StateError>;
}

/// The key in a file of the data folder, for the connector's own user only.
struct KeyFile {
    dir: PathBuf,
}

impl KeyFile {
    fn path(&self) -> PathBuf {
        self.dir.join(KEY_FILE)
    }
}

impl KeyStore for KeyFile {
    fn place(&self) -> String {
        self.path().display().to_string()
    }

    fn get(&self) -> Result<Option<String>, StateError> {
        let path = self.path();
        match read(&path)? {
            None => Ok(None),
            Some(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| StateError::BadKey { path }),
        }
    }

    fn set(&self, key: &str) -> Result<(), StateError> {
        write_atomic(&self.path(), key.as_bytes())
    }

    fn clear(&self) -> Result<(), StateError> {
        let path = self.path();
        match std::fs::remove_file(&path) {
            // Synced, so a power cut doesn't bring the key back.
            Ok(()) => sync_dir(&self.dir),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io(&path, "removed")(error)),
        }
        Ok(())
    }
}

/// The connector's data folder, and what is in it.
pub struct Store {
    dir: PathBuf,
    keys: Box<dyn KeyStore>,
    state: Mutex<State>,
    key: Mutex<Option<String>>,
    /// Counts the changes to the state and the key, for whoever waits for
    /// one ([`Store::changes`]).
    changes: watch::Sender<u64>,
}

impl Store {
    /// Reads the data folder, making it when it isn't there. No
    /// `state.json` is a connector that was never set up; no `key` is one
    /// that isn't paired.
    pub fn open(dir: &Path) -> Result<Store, StateError> {
        Store::open_with(
            dir,
            Box::new(KeyFile {
                dir: dir.to_owned(),
            }),
        )
    }

    /// [`Store::open`], with the key kept in `keys` instead of a file.
    pub fn open_with(dir: &Path, keys: Box<dyn KeyStore>) -> Result<Store, StateError> {
        std::fs::create_dir_all(dir).map_err(io(dir, "made"))?;
        sweep(dir, &[STATE_FILE, KEY_FILE]);
        let path = dir.join(STATE_FILE);
        let mut state = match read(&path)? {
            None => State::default(),
            // Where the file stops being a state, and not what it says
            // there: that can be a secret.
            Some(bytes) => {
                serde_json::from_slice::<State>(&bytes).map_err(|error| StateError::Corrupt {
                    path,
                    reason: format!("line {}, column {}", error.line(), error.column()),
                })?
            }
        };
        if state.name.is_empty() {
            state.name = default_name();
        }
        let key = keys
            .get()?
            .map(|key| key.trim().to_owned())
            .filter(|key| !key.is_empty());
        // A key of another shape is one Rollcall would never take: the
        // connector is as good as not paired. What is kept is left as it is.
        let key = key.filter(|key| {
            let ok = is_key(key);
            if !ok {
                tracing::warn!(
                    kept = %keys.place(),
                    "what is kept as the key isn't a Rollcall Connector's key: this one counts as not paired"
                );
            }
            ok
        });
        Ok(Store {
            dir: dir.to_owned(),
            keys,
            state: Mutex::new(state),
            key: Mutex::new(key),
            changes: watch::Sender::new(0),
        })
    }

    /// The data folder.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The state as it is now.
    pub fn get(&self) -> State {
        lock(&self.state).clone()
    }

    /// Changes the state and writes it. When the write fails, the state
    /// stays as it was.
    pub fn update(&self, f: impl FnOnce(&mut State)) -> Result<(), StateError> {
        self.update_if(|state| {
            f(state);
            true
        })
        .map(|_| ())
    }

    /// [`Store::update`] when `f` says it changed something (true), and
    /// nothing at all, no write and no change told, when it says not.
    /// Whether it wrote.
    pub fn update_if(&self, f: impl FnOnce(&mut State) -> bool) -> Result<bool, StateError> {
        // Held through the write, so two changes can't pass each other on
        // the way to the file.
        let mut state = lock(&self.state);
        let mut next = state.clone();
        if !f(&mut next) {
            return Ok(false);
        }
        let path = self.dir.join(STATE_FILE);
        let text = serde_json::to_vec_pretty(&next).map_err(|error| StateError::Io {
            path: path.clone(),
            action: "written",
            source: error.into(),
        })?;
        write_atomic(&path, &text)?;
        *state = next;
        self.changed();
        Ok(true)
    }

    /// The key Rollcall gave this connector, or none when it isn't paired.
    pub fn key(&self) -> Option<String> {
        lock(&self.key).clone()
    }

    /// Keeps the key, readable by the connector's own user only, or removes
    /// it.
    pub fn set_key(&self, key: Option<&str>) -> Result<(), StateError> {
        let mut kept = lock(&self.key);
        match key {
            Some(key) => self.keys.set(key)?,
            None => self.keys.clear()?,
        }
        *kept = key.map(str::to_owned);
        self.changed();
        Ok(())
    }

    /// Tells of every change to the state or the key from now on. What
    /// changed isn't said: read it again.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn changed(&self) {
        self.changes
            .send_modify(|count| *count = count.wrapping_add(1));
    }
}

impl fmt::Debug for State {
    /// Without the hashes and the certificate: a state can end up in a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let set = |value: &Option<String>| if value.is_some() { "set" } else { "none" };
        f.debug_struct("State")
            .field("address", &self.address)
            .field("name", &self.name)
            .field("list", &self.list)
            .field("suggestions", &self.suggestions)
            .field("trust_pem", &set(&self.trust_pem))
            .field("password_hash", &set(&self.password_hash))
            .field("setup_code_hash", &set(&self.setup_code_hash))
            .field("computers", &self.computers.len())
            .finish()
    }
}

/// The name a connector has before the customer gives it one: the machine's
/// (in Docker, the container's).
fn default_name() -> String {
    let var = if cfg!(windows) {
        "COMPUTERNAME"
    } else {
        "HOSTNAME"
    };
    std::env::var(var)
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .as_deref()
        .and_then(rollcall_link::discover::clean)
        .unwrap_or_else(|| "Rollcall Connector".to_owned())
}

/// A lock that a panic elsewhere doesn't take away: what it guards is
/// only ever changed whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn io(path: &Path, action: &'static str) -> impl FnOnce(io::Error) -> StateError {
    let path = path.to_owned();
    move |source| StateError::Io {
        path,
        action,
        source,
    }
}

/// What is in the file, or none when there is no such file.
fn read(path: &Path) -> Result<Option<Vec<u8>>, StateError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io(path, "read")(error)),
    }
}

/// The name of the file a write to `name` is made in first.
fn temp_name(name: &str) -> String {
    format!(".{name}.{}.tmp", uuid::Uuid::new_v4())
}

/// Removes the files a write left when the connector was stopped in the
/// middle of it: one of them can hold a key. Only files with the names
/// [`write_atomic`] gives to `names`; one that can't be removed is left.
pub(crate) fn sweep(dir: &Path, names: &[&str]) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    for file in files.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        let ours = names.iter().any(|of| {
            name.strip_prefix(&format!(".{of}."))
                .and_then(|rest| rest.strip_suffix(".tmp"))
                .is_some_and(|id| uuid::Uuid::try_parse(id).is_ok())
        });
        if ours && file.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    sync_dir(dir);
}

/// Has the system keep a folder's names (a new file, one renamed, one
/// removed) through a power cut, where it can: Windows has no such call
/// for a folder. It is a help, not a promise, so a failure is let go.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    let _ = std::fs::File::open(dir).and_then(|dir| dir.sync_all());
    #[cfg(not(unix))]
    let _ = dir;
}

/// Writes `bytes` to a new file beside `path`, for the connector's own user
/// only, and then puts it in `path`'s place: whoever reads `path` finds
/// the old file or the new one, never half of one.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StateError> {
    use std::io::Write;

    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(temp_name(&name));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temp, path));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(io(path, "written")(error));
    }
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rollcall_link::ConnectionKind;
    use rollcall_link::discover::Found;

    /// A folder of the test's own, removed when the test ends.
    pub(crate) struct Dir(pub(crate) PathBuf);

    impl Dir {
        pub(crate) fn new() -> Dir {
            Dir(std::env::temp_dir().join(format!("rc-connector-{}", Uuid::new_v4())))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const KEY: &str = "rch_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn full() -> State {
        let entry = Entry::by_hand(
            ConnectionKind::Moonraker,
            "192.168.1.50",
            7125,
            Some("Voron".into()),
        )
        .unwrap();
        State {
            address: Some("https://rollcall.example.com".into()),
            name: "Garage".into(),
            suggestions: vec![Suggestion {
                id: Uuid::new_v4(),
                source: None,
                via: Some(crate::list::Via::Ssdp),
                seen: "2026-12-27T10:00:00Z".parse().unwrap(),
                found: Found {
                    kind: ConnectionKind::Bambu,
                    host: "192.168.1.61".into(),
                    name: Some("Workshop P1P".into()),
                    serial: Some("01P00A123456789".into()),
                    model: Some("P1P".into()),
                },
                moves: Some(entry.id),
            }],
            list: vec![entry],
            trust_pem: Some("-----BEGIN CERTIFICATE-----\n".into()),
            password_hash: Some("$argon2id$v=19$hash".into()),
            setup_code_hash: Some("$argon2id$v=19$code".into()),
            computers: vec![Computer {
                id: Uuid::new_v4(),
                name: "Workshop PC".into(),
                code_hash: "ab".repeat(32),
                added: "2027-01-01T10:00:00Z".parse().unwrap(),
            }],
        }
    }

    #[test]
    fn state_survives_restart_and_corruption_is_loud() {
        let dir = Dir::new();
        // A new folder: never set up, not paired, and it is made.
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.key(), None);
        let fresh = store.get();
        assert!(!fresh.name.is_empty());
        assert_eq!(
            State {
                name: String::new(),
                ..fresh
            },
            State::default()
        );

        let state = full();
        store.update(|s| *s = state.clone()).unwrap();
        store.set_key(Some(KEY)).unwrap();
        assert_eq!(store.get(), state);
        assert_eq!(store.key().as_deref(), Some(KEY));
        drop(store);

        // A restart reads the same back, and no temporary file is left.
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.get(), state);
        assert_eq!(store.key().as_deref(), Some(KEY));
        let mut names: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, [KEY_FILE, STATE_FILE]);

        // The key file gone (a volume that lost it): not paired, and the
        // rest is kept.
        std::fs::remove_file(dir.0.join(KEY_FILE)).unwrap();
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.key(), None);
        assert_eq!(store.get(), state);
        // Unpairing where there is no key is no error.
        store.set_key(None).unwrap();
        store.set_key(Some(KEY)).unwrap();
        store.set_key(None).unwrap();
        assert_eq!(store.key(), None);
        assert!(!dir.0.join(KEY_FILE).exists());
        drop(store);

        // A state file that isn't one stops the start, names the file, and
        // is left as it was.
        let path = dir.0.join(STATE_FILE);
        for garbage in ["not json {", "", "[1, 2]", r#"{"list": "none"}"#] {
            std::fs::write(&path, garbage).unwrap();
            let Err(error) = Store::open(&dir.0) else {
                panic!("opened {garbage:?}");
            };
            match &error {
                StateError::Corrupt { path: named, .. } => assert_eq!(named, &path),
                other => panic!("{garbage:?}: {other:?}"),
            }
            assert!(
                error.to_string().contains(&path.display().to_string()),
                "{error}"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), garbage);
        }
    }

    #[test]
    fn a_start_removes_what_a_stopped_write_left() {
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        store.update(|s| s.name = "Garage".into()).unwrap();
        store.set_key(Some(KEY)).unwrap();
        drop(store);
        // A stop between writing a new file and putting it in place.
        let stale = [
            format!(".{KEY_FILE}.{}.tmp", Uuid::new_v4()),
            format!(".{STATE_FILE}.{}.tmp", Uuid::new_v4()),
        ];
        // Not the connector's own to remove.
        let others = ["notes.tmp", ".key.backup", "key.tmp", ".other.1.tmp"];
        for name in stale.iter().map(String::as_str).chain(others) {
            std::fs::write(dir.0.join(name), KEY).unwrap();
        }
        std::fs::create_dir(dir.0.join(".key.folder.tmp")).unwrap();

        let store = Store::open(&dir.0).unwrap();
        for name in &stale {
            assert!(!dir.0.join(name).exists(), "{name}");
        }
        for name in others {
            assert!(dir.0.join(name).exists(), "{name}");
        }
        assert!(dir.0.join(".key.folder.tmp").is_dir());
        assert_eq!(store.key().as_deref(), Some(KEY));
        assert_eq!(store.get().name, "Garage");
    }

    #[test]
    fn a_key_file_that_is_no_key_says_so() {
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        store.update(|s| s.name = "Garage".into()).unwrap();
        drop(store);
        let path = dir.0.join(KEY_FILE);
        std::fs::write(&path, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        let Err(error) = Store::open(&dir.0) else {
            panic!("opened");
        };
        match &error {
            StateError::BadKey { path: named } => assert_eq!(named, &path),
            other => panic!("{other:?}"),
        }
        let said = error.to_string();
        assert!(said.contains(&path.display().to_string()), "{said}");
        assert!(said.contains("pair again"), "{said}");
        assert!(!said.contains("state file"), "{said}");
        // Left as it was, and so is the state.
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe, 0x00, 0x80]);
        std::fs::remove_file(&path).unwrap();
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.key(), None);
        assert_eq!(store.get().name, "Garage");
        // An empty key file is no key.
        std::fs::write(&path, " \n").unwrap();
        assert_eq!(Store::open(&dir.0).unwrap().key(), None);
    }

    #[test]
    fn a_key_of_another_shape_is_no_key() {
        assert!(is_key(KEY));
        let upper = KEY.to_uppercase().replace("RCH_", "rch_");
        let short = &KEY[..KEY.len() - 1];
        let long = format!("{KEY}0");
        let other = KEY.replace("rch_", "rcs_");
        let not_hex = format!("rch_{}", "g".repeat(64));
        for bad in ["", "rch_", &upper, short, &long, &other, &not_hex] {
            assert!(!is_key(bad), "{bad}");
            let dir = Dir::new();
            std::fs::create_dir_all(&dir.0).unwrap();
            let path = dir.0.join(KEY_FILE);
            std::fs::write(&path, bad).unwrap();
            // Not paired, and the file is left for whoever put it there.
            assert_eq!(Store::open(&dir.0).unwrap().key(), None, "{bad}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), *bad);
        }
        // What an editor leaves around a key is no part of it.
        let dir = Dir::new();
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(dir.0.join(KEY_FILE), format!("{KEY}\r\n")).unwrap();
        assert_eq!(Store::open(&dir.0).unwrap().key().as_deref(), Some(KEY));
    }

    #[test]
    fn every_change_is_told() {
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut changes = store.changes();
        assert!(!changes.has_changed().unwrap());
        store.update(|s| s.name = "Garage".into()).unwrap();
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();
        store.set_key(Some(KEY)).unwrap();
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();
        // A write that failed changed nothing.
        std::fs::remove_dir_all(&dir.0).unwrap();
        assert!(store.update(|s| s.name = "Other".into()).is_err());
        assert!(!changes.has_changed().unwrap());
    }

    #[test]
    fn update_if_writes_only_a_change() {
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        let changes = store.changes();
        // Nothing to change: nothing written, nothing told.
        assert!(
            !store
                .update_if(|s| {
                    s.name = "Garage".into();
                    false
                })
                .unwrap()
        );
        assert!(!changes.has_changed().unwrap());
        assert!(!dir.0.join(STATE_FILE).exists());
        assert_ne!(store.get().name, "Garage");
        assert!(
            store
                .update_if(|s| {
                    s.name = "Garage".into();
                    true
                })
                .unwrap()
        );
        assert!(changes.has_changed().unwrap());
        assert_eq!(Store::open(&dir.0).unwrap().get().name, "Garage");
    }

    #[test]
    fn an_older_state_file_is_read() {
        let dir = Dir::new();
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(
            dir.0.join(STATE_FILE),
            r#"{"name": "Garage", "list": [{"id": "018f4c1e-0000-7000-8000-000000000001",
                "kind": "bambu", "host": "192.168.1.9", "ports": [8883, 990]}],
                "suggestions": [{"found": {"kind": "moonraker", "host": "192.168.1.30"},
                "source": "192.168.1.1"}]}"#,
        )
        .unwrap();
        let state = Store::open(&dir.0).unwrap().get();
        assert_eq!(state.name, "Garage");
        assert_eq!(state.list.len(), 1);
        assert_eq!(state.list[0].ports, vec![8883, 990]);
        assert_eq!(state.list[0].serial, None);
        assert_eq!(state.address, None);
        assert_eq!(state.password_hash, None);
        // Kept before suggestions said how they were found.
        assert_eq!(state.suggestions.len(), 1);
        assert_eq!(state.suggestions[0].via, None);
        assert_eq!(
            state.suggestions[0].source,
            Some("192.168.1.1".parse().unwrap())
        );
    }

    use std::sync::Arc;

    /// A key kept in memory, or a place that refuses every change.
    struct Elsewhere(Arc<Mutex<Option<String>>>, bool);

    impl KeyStore for Elsewhere {
        fn place(&self) -> String {
            "elsewhere".into()
        }
        fn get(&self) -> Result<Option<String>, StateError> {
            Ok(lock(&self.0).clone())
        }
        fn set(&self, key: &str) -> Result<(), StateError> {
            self.put(Some(key.to_owned()), "kept")
        }
        fn clear(&self) -> Result<(), StateError> {
            self.put(None, "removed")
        }
    }

    impl Elsewhere {
        fn put(&self, key: Option<String>, action: &'static str) -> Result<(), StateError> {
            if self.1 {
                return Err(StateError::KeyStore {
                    action,
                    reason: "it was refused".into(),
                });
            }
            *lock(&self.0) = key;
            Ok(())
        }
    }

    #[test]
    fn a_key_kept_elsewhere_is_in_no_file() {
        let dir = Dir::new();
        let kept = Arc::new(Mutex::new(None));
        let open =
            |refuses| Store::open_with(&dir.0, Box::new(Elsewhere(kept.clone(), refuses))).unwrap();
        let store = open(false);
        assert_eq!(store.key(), None);
        store.update(|s| s.name = "Garage".into()).unwrap();
        store.set_key(Some(KEY)).unwrap();
        assert_eq!(lock(&kept).as_deref(), Some(KEY));
        assert!(!dir.0.join(KEY_FILE).exists());
        drop(store);

        // After a restart it is read back. A place that refuses to remove
        // it leaves the connector paired, as the error says.
        let store = open(true);
        assert_eq!(store.key().as_deref(), Some(KEY));
        let error = store.set_key(None).unwrap_err().to_string();
        assert_eq!(
            error,
            "The Rollcall Connector's key couldn't be removed: it was refused"
        );
        assert_eq!(store.key().as_deref(), Some(KEY));
        drop(store);

        let store = open(false);
        store.set_key(None).unwrap();
        assert_eq!(store.key(), None);
        assert_eq!(*lock(&kept), None);
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        let before = store.get();
        // The folder gone from under the connector.
        std::fs::remove_dir_all(&dir.0).unwrap();
        let error = store.update(|s| s.name = "Other".into()).unwrap_err();
        assert!(matches!(error, StateError::Io { .. }), "{error}");
        assert_eq!(store.get(), before);
        assert!(store.set_key(Some(KEY)).is_err());
        assert_eq!(store.key(), None);
    }

    #[test]
    fn debug_shows_no_secret() {
        let shown = format!("{:?}", full());
        assert!(shown.contains("Garage"), "{shown}");
        assert!(!shown.contains("argon2id"), "{shown}");
        assert!(!shown.contains("BEGIN CERTIFICATE"), "{shown}");
    }

    #[cfg(unix)]
    #[test]
    fn files_are_for_the_connector_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        let store = Store::open(&dir.0).unwrap();
        store.update(|s| s.name = "Garage".into()).unwrap();
        store.set_key(Some(KEY)).unwrap();
        for file in [KEY_FILE, STATE_FILE] {
            let mode = std::fs::metadata(dir.0.join(file))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{file}");
        }
    }
}
