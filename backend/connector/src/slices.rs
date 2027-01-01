//! Slices on their way to Rollcall: what the slicer script handed to this
//! connector, kept in `slices/` in its data folder, a file for each, until
//! Rollcall has it.
//!
//! [`Slices::run`] sends them as they come, and again later when Rollcall
//! couldn't be reached. The tunnel sends them too, before it opens again
//! ([`crate::link`]): a print that Rollcall hears of first can't take a slice
//! that comes after it. Each goes with the id the script gave it, so one
//! sent again after a lost answer is logged once.

use crate::link::reason;
use crate::pair;
use crate::state::{self, StateError, Store, is_key};
use chrono::{DateTime, Utc};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

/// The folder the slices are in, in the data folder.
pub const SLICES_DIR: &str = "slices";
/// The most slices kept. Past it, the oldest goes.
pub const MAX_KEPT: usize = 100;
/// How long one is kept: Rollcall counts an older one as made this long ago.
const KEEP: chrono::Duration = chrono::Duration::hours(24);
/// The first wait before trying again, and the longest.
const FIRST_WAIT: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(300);
/// The longest `Retry-After` that is kept to as it is.
const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(3600);
/// How long Rollcall may take with one slice.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Why slices wait, for the connector's page.
mod why {
    pub const OFF: &str = "Choose an account for this Rollcall Connector's slices in Rollcall, under Settings › Apps and printers.";
    pub const OLD: &str = "Rollcall needs an update to take slices.";
    pub const KEY: &str = "Rollcall doesn't know this Rollcall Connector any more, or something in front of it refused the slice (401).";
    pub const BUSY: &str = "Rollcall asked to wait, or isn't answering.";
    pub const NOT_ROLLCALL: &str = "What answered at Rollcall's address isn't Rollcall.";
}

/// A slice, as it is kept here and sent to Rollcall.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slice {
    /// Made by the script, for this one slice.
    pub id: Uuid,
    pub name: String,
    pub sliced_at: DateTime<Utc>,
    /// The G-code's lines that say what it uses.
    pub gcode: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    slice: Slice,
    /// The computer it came from.
    from: Uuid,
    kept_at: DateTime<Utc>,
}

/// Why a slice wasn't taken.
#[derive(Debug, thiserror::Error)]
pub enum AddError {
    #[error("This Rollcall Connector isn't paired with Rollcall.")]
    NotPaired,
    #[error(transparent)]
    NotSaved(#[from] StateError),
}

/// What the page is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub waiting: usize,
    /// Why they wait; none while they are being sent.
    pub why: Option<&'static str>,
    /// The last one Rollcall took since the connector started, and when.
    pub last: Option<(String, DateTime<Utc>)>,
    /// What became of the last one that was dropped, in words.
    pub dropped: Option<String>,
}

#[derive(Default)]
struct Inner {
    /// Oldest first.
    kept: Vec<Kept>,
    why: Option<&'static str>,
    last: Option<(String, DateTime<Utc>)>,
    dropped: Option<String>,
    /// Nothing is sent before this.
    not_before: Option<Instant>,
}

/// How requests to Rollcall are made.
#[derive(Clone, Copy)]
enum Wire {
    Tls,
    /// Tests only: without TLS, to this machine.
    #[cfg(any(test, feature = "test-plain"))]
    Plain,
}

/// The slices kept here. One for each data folder.
pub struct Slices {
    dir: PathBuf,
    store: Arc<Store>,
    wire: Wire,
    inner: Mutex<Inner>,
    /// Held while they are sent, so none is sent by two at once.
    sending: tokio::sync::Mutex<()>,
    added: Notify,
}

/// What Rollcall said to one slice.
enum Answer {
    Taken,
    /// It can't be read: no use sending it again.
    Unreadable,
    /// Kept, for the reason given, and for how long Rollcall said to wait.
    Later(&'static str, Option<Duration>),
}

/// Where slices go, and with which key. A change may mean what failed works.
type Target = (Url, String, Option<String>);

impl Slices {
    /// Reads the slices left from before. None are kept for a connector that
    /// isn't paired: they were for a Rollcall it has forgotten.
    pub fn open(store: Arc<Store>) -> Result<Arc<Slices>, StateError> {
        Slices::with(store, Wire::Tls)
    }

    /// Tests only: [`Slices::open`] for a Rollcall without TLS.
    #[cfg(any(test, feature = "test-plain"))]
    pub fn plain_for_tests(store: Arc<Store>) -> Result<Arc<Slices>, StateError> {
        Slices::with(store, Wire::Plain)
    }

    fn with(store: Arc<Store>, wire: Wire) -> Result<Arc<Slices>, StateError> {
        let dir = store.dir().join(SLICES_DIR);
        let failed = |source| StateError::Io {
            path: dir.clone(),
            action: "read",
            source,
        };
        std::fs::create_dir_all(&dir).map_err(failed)?;
        let mut kept: Vec<Kept> = Vec::new();
        for file in std::fs::read_dir(&dir).map_err(failed)?.flatten() {
            let path = file.path();
            let read = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
            match read {
                Some(one) if path == file_of(&dir, one.slice.id) => kept.push(one),
                // Half-written when the connector was stopped: the script was
                // never told it was taken.
                _ if path.extension().is_some_and(|e| e == "tmp") => {
                    let _ = std::fs::remove_file(&path);
                }
                _ => tracing::warn!(file = %path.display(), "not a slice; left alone"),
            }
        }
        kept.sort_by_key(|k| k.kept_at);
        let slices = Arc::new(Slices {
            dir,
            store,
            wire,
            inner: Mutex::new(Inner {
                kept,
                ..Inner::default()
            }),
            sending: tokio::sync::Mutex::new(()),
            added: Notify::new(),
        });
        if slices.store.key().is_none() {
            slices.clear();
        }
        Ok(slices)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn forget(&self, id: Uuid) {
        if let Err(error) = std::fs::remove_file(file_of(&self.dir, id))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%id, %error, "a slice's file couldn't be removed");
        }
    }

    /// Keeps a slice from the computer `from`, on the disk once this returns.
    /// It takes the place of one of the same name from there.
    pub fn add(&self, slice: Slice, from: Uuid) -> Result<(), AddError> {
        self.add_at(slice, from, Utc::now())
    }

    fn add_at(&self, mut slice: Slice, from: Uuid, now: DateTime<Utc>) -> Result<(), AddError> {
        slice.sliced_at = slice.sliced_at.min(now);
        let one = Kept {
            slice,
            from,
            kept_at: now,
        };
        // Held throughout, and the key looked at inside: unpairing forgets
        // the key first and then empties the folder, so none slips in between.
        let mut inner = self.lock();
        if self.store.key().is_none() {
            return Err(AddError::NotPaired);
        }
        let path = file_of(&self.dir, one.slice.id);
        let text = serde_json::to_vec(&one).map_err(|error| StateError::Io {
            path: path.clone(),
            action: "written",
            source: error.into(),
        })?;
        state::write_atomic(&path, &text)?;
        let name = one.slice.name.to_lowercase();
        let id = one.slice.id;
        inner.kept.retain(|k| {
            let replaced = k.from == from && k.slice.name.to_lowercase() == name;
            if replaced && k.slice.id != id {
                self.forget(k.slice.id);
            }
            !replaced && k.slice.id != id
        });
        inner.kept.push(one);
        while inner.kept.len() > MAX_KEPT {
            let oldest = inner.kept.remove(0);
            self.forget(oldest.slice.id);
            inner.dropped = Some(format!(
                "{} was dropped: at most {MAX_KEPT} slices are kept.",
                oldest.slice.name
            ));
        }
        drop(inner);
        self.added.notify_one();
        Ok(())
    }

    /// Drops every slice: the connector was unpaired.
    pub fn clear(&self) {
        let mut inner = self.lock();
        for k in &inner.kept {
            self.forget(k.slice.id);
        }
        *inner = Inner::default();
    }

    /// Drops the slices of a computer that was removed.
    pub fn clear_from(&self, from: Uuid) {
        self.lock().kept.retain(|k| {
            if k.from == from {
                self.forget(k.slice.id);
            }
            k.from != from
        });
    }

    pub fn status(&self) -> Status {
        let inner = self.lock();
        Status {
            waiting: inner.kept.len(),
            why: inner.why.filter(|_| !inner.kept.is_empty()),
            last: inner.last.clone(),
            dropped: inner.dropped.clone(),
        }
    }

    fn expire(&self, now: DateTime<Utc>) {
        let mut inner = self.lock();
        let mut dropped = None;
        inner.kept.retain(|k| {
            let old = now - k.kept_at > KEEP;
            if old {
                self.forget(k.slice.id);
                dropped = Some(format!("{} was dropped: it waited 24 hours.", k.slice.name));
            }
            !old
        });
        if dropped.is_some() {
            inner.dropped = dropped;
        }
    }

    fn target(&self) -> Option<Target> {
        let key = self.store.key().filter(|key| is_key(key))?;
        let state = self.store.get();
        let address = pair::saved(&state.address?).ok()?;
        Some((address, key, state.trust_pem))
    }

    /// Sends what waits, oldest first, until one has to wait longer. Whether
    /// none is left. Stopped halfway, what it was sending is sent again.
    pub async fn flush(&self) -> bool {
        let _sending = self.sending.lock().await;
        self.expire(Utc::now());
        loop {
            let next = {
                let inner = self.lock();
                let Some(next) = inner.kept.first() else {
                    return true;
                };
                if inner.not_before.is_some_and(|at| Instant::now() < at) {
                    return false;
                }
                next.slice.clone()
            };
            let Some(target) = self.target() else {
                return false;
            };
            let answer = match self.send(&target, &next).await {
                Ok(answer) => answer,
                Err(why) => Answer::Later(why, None),
            };
            let mut inner = self.lock();
            match answer {
                Answer::Taken => inner.last = Some((next.name.clone(), Utc::now())),
                Answer::Unreadable => {
                    tracing::warn!(id = %next.id, "Rollcall couldn't read a slice; it was dropped");
                    inner.dropped = Some(format!(
                        "{} was dropped: Rollcall couldn't read it.",
                        next.name
                    ));
                }
                Answer::Later(why, wait) => {
                    if inner.why != Some(why) {
                        tracing::info!(why, waiting = inner.kept.len(), "slices wait");
                    }
                    inner.why = Some(why);
                    inner.not_before =
                        wait.map(|wait| Instant::now() + wait.min(LONGEST_RETRY_AFTER));
                    return false;
                }
            }
            (inner.why, inner.not_before) = (None, None);
            inner.kept.retain(|k| k.slice.id != next.id);
            self.forget(next.id);
        }
    }

    fn client(&self, trust: Option<&str>) -> Result<reqwest::Client, &'static str> {
        let builder = pair::builder().timeout(TIMEOUT);
        let builder = match self.wire {
            Wire::Tls => {
                let tls = crate::trust::client_config(trust).map_err(|_| reason::TRUST)?;
                builder
                    .https_only(true)
                    .use_preconfigured_tls((*tls).clone())
            }
            #[cfg(any(test, feature = "test-plain"))]
            Wire::Plain => builder,
        };
        builder.build().map_err(|_| reason::UNREACHABLE)
    }

    async fn send(
        &self,
        (address, key, trust): &Target,
        slice: &Slice,
    ) -> Result<Answer, &'static str> {
        let client = self.client(trust.as_deref())?;
        let body = serde_json::to_vec(slice).map_err(|_| why::NOT_ROLLCALL)?;
        let mut answer = client
            .post(pair::endpoint(address, "api/connector/slice"))
            .header(CONTENT_TYPE, "application/json")
            .header(AUTHORIZATION, format!("Bearer {key}"))
            .body(body)
            .send()
            .await
            .map_err(|error| {
                if pair::distrusted(&error) {
                    reason::CERTIFICATE
                } else if address.scheme() != "https" && matches!(self.wire, Wire::Tls) {
                    reason::NOT_HTTPS
                } else {
                    reason::UNREACHABLE
                }
            })?;
        let wait = answer
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| pair::retry_after(value, SystemTime::now()));
        Ok(match answer.status().as_u16() {
            // Rollcall says nothing more. A sign-in page in front of it does,
            // and that one hasn't taken anything.
            200 | 201 => match answer.chunk().await {
                Ok(None) => Answer::Taken,
                Ok(Some(_)) => Answer::Later(why::NOT_ROLLCALL, None),
                Err(_) => Answer::Later(reason::UNREACHABLE, None),
            },
            400 | 413 => Answer::Unreadable,
            // Not soon: each counts as a wrong key there.
            401 => Answer::Later(why::KEY, Some(LONGEST_WAIT)),
            403 => Answer::Later(why::OFF, None),
            404 | 405 => Answer::Later(why::OLD, None),
            429 | 500..=599 => Answer::Later(why::BUSY, wait),
            _ => Answer::Later(why::NOT_ROLLCALL, None),
        })
    }

    /// Sends slices as they come, and the ones that had to wait again later,
    /// until `shutdown`.
    pub async fn run(self: Arc<Slices>, shutdown: CancellationToken) {
        let mut changes = self.store.changes();
        let mut wait = FIRST_WAIT;
        loop {
            changes.mark_unchanged();
            let target = self.target();
            let done = tokio::select! {
                () = shutdown.cancelled() => return,
                done = self.flush() => done,
            };
            let mut until = None;
            if done {
                wait = FIRST_WAIT;
            } else {
                let at = Instant::now() + wait;
                until = Some(self.lock().not_before.map_or(at, |told| told.max(at)));
                wait = (wait * 2).min(LONGEST_WAIT);
            }
            loop {
                let ring = async {
                    match until {
                        Some(until) => tokio::time::sleep_until(until).await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    () = shutdown.cancelled() => return,
                    () = ring => break,
                    () = self.added.notified() => break,
                    _ = changes.changed() => {
                        // The store also changes for what discovery hears.
                        if self.target() != target {
                            self.lock().not_before = None;
                            wait = FIRST_WAIT;
                            break;
                        }
                    }
                }
            }
        }
    }
}

fn file_of(dir: &std::path::Path, id: Uuid) -> PathBuf {
    dir.join(format!("{id}.json"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::state::tests::Dir;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::{Json, Router, routing::post};
    use serde_json::Value;

    const KEY: &str = "rch_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    type Says = Arc<Mutex<(StatusCode, &'static str, Option<u64>)>>;

    /// A pretend Rollcall: what it answers, and the slices it was sent.
    pub(crate) struct Rollcall {
        pub(crate) address: String,
        pub(crate) says: Says,
        pub(crate) got: Arc<Mutex<Vec<Value>>>,
    }

    impl Rollcall {
        pub(crate) async fn start() -> Rollcall {
            let says: Says = Arc::new(Mutex::new((StatusCode::CREATED, "", None)));
            let got = Arc::new(Mutex::new(Vec::new()));
            let (s, g) = (says.clone(), got.clone());
            let app = Router::new().route(
                "/api/connector/slice",
                post(async move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["authorization"], format!("Bearer {KEY}"));
                    g.lock().unwrap().push(body);
                    let (status, text, wait) = *s.lock().unwrap();
                    let mut res = (status, text).into_response();
                    if let Some(wait) = wait {
                        res.headers_mut().insert("retry-after", wait.into());
                    }
                    res
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Rollcall { address, says, got }
        }

        fn say(&self, status: u16, text: &'static str, wait: Option<u64>) {
            *self.says.lock().unwrap() = (StatusCode::from_u16(status).unwrap(), text, wait);
        }

        fn names(&self) -> Vec<String> {
            let got = self.got.lock().unwrap();
            got.iter()
                .map(|s| s["name"].as_str().unwrap().to_owned())
                .collect()
        }
    }

    pub(crate) fn paired(dir: &Dir, address: &str) -> Arc<Store> {
        let store = Arc::new(Store::open(&dir.0).unwrap());
        store
            .update(|s| s.address = Some(address.to_owned()))
            .unwrap();
        store.set_key(Some(KEY)).unwrap();
        store
    }

    pub(crate) fn slice(name: &str) -> Slice {
        Slice {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            sliced_at: Utc::now(),
            gcode: "; filament used [g] = 1.5\n".to_owned(),
        }
    }

    fn files(dir: &Dir) -> usize {
        std::fs::read_dir(dir.0.join(SLICES_DIR)).unwrap().count()
    }

    #[tokio::test]
    async fn they_go_oldest_first_and_a_restart_keeps_them() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let store = paired(&dir, &rollcall.address);
        let slices = Slices::plain_for_tests(store.clone()).unwrap();
        let (pc, mac) = (Uuid::new_v4(), Uuid::new_v4());
        let first = slice("Dragon.gcode");
        slices.add(first.clone(), pc).unwrap();
        slices.add(slice("Fox.gcode"), pc).unwrap();
        // The same name from another computer is another slice.
        slices.add(slice("dragon.gcode"), mac).unwrap();
        drop(slices);

        let slices = Slices::plain_for_tests(store).unwrap();
        assert_eq!(slices.status().waiting, 3);
        assert!(slices.flush().await);
        assert_eq!(
            rollcall.names(),
            ["Dragon.gcode", "Fox.gcode", "dragon.gcode"]
        );
        // What Rollcall reads, and nothing about the computer.
        let sent = rollcall.got.lock().unwrap()[0].clone();
        assert_eq!(sent, serde_json::to_value(&first).unwrap());
        assert_eq!(files(&dir), 0);
        let status = slices.status();
        assert_eq!((status.waiting, status.why), (0, None));
        assert_eq!(status.last.unwrap().0, "dragon.gcode");
    }

    #[tokio::test]
    async fn one_of_the_same_name_takes_its_place() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let slices = Slices::plain_for_tests(paired(&dir, &rollcall.address)).unwrap();
        let pc = Uuid::new_v4();
        slices.add(slice("Dragon.gcode"), pc).unwrap();
        let newer = slice("DRAGON.gcode");
        slices.add(newer.clone(), pc).unwrap();
        // The same one again, after a lost answer.
        slices.add(newer, pc).unwrap();
        assert_eq!((slices.status().waiting, files(&dir)), (1, 1));
        assert!(slices.flush().await);
        assert_eq!(rollcall.names(), ["DRAGON.gcode"]);
    }

    #[tokio::test]
    async fn what_rollcall_answers_decides_what_becomes_of_one() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let slices = Slices::plain_for_tests(paired(&dir, &rollcall.address)).unwrap();
        slices.add(slice("Dragon.gcode"), Uuid::new_v4()).unwrap();
        let kept: [(u16, &str, &str); 6] = [
            (403, "", why::OFF),
            (404, "", why::OLD),
            (503, "", why::BUSY),
            (302, "", why::NOT_ROLLCALL),
            // A sign-in page in front of Rollcall.
            (200, "<html>", why::NOT_ROLLCALL),
            (401, "", why::KEY),
        ];
        for (status, text, why) in kept {
            rollcall.say(status, text, None);
            assert!(!slices.flush().await, "{status}");
            let now = slices.status();
            assert_eq!((now.waiting, now.why), (1, Some(why)), "{status}");
        }
        // A 401 isn't tried again soon, whoever asks.
        let asked = rollcall.names().len();
        rollcall.say(201, "", None);
        assert!(!slices.flush().await);
        assert_eq!(rollcall.names().len(), asked);

        for status in [400, 413] {
            slices.clear();
            slices.add(slice("Bad.gcode"), Uuid::new_v4()).unwrap();
            rollcall.say(status, "", None);
            assert!(slices.flush().await);
            let now = slices.status();
            assert_eq!((now.waiting, now.last), (0, None));
            assert!(now.dropped.unwrap().starts_with("Bad.gcode was dropped"));
        }
        // One Rollcall had already.
        slices.add(slice("Fox.gcode"), Uuid::new_v4()).unwrap();
        rollcall.say(200, "", None);
        assert!(slices.flush().await);
        assert_eq!(files(&dir), 0);
    }

    #[tokio::test]
    async fn it_waits_as_long_as_rollcall_says() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let slices = Slices::plain_for_tests(paired(&dir, &rollcall.address)).unwrap();
        slices.add(slice("Dragon.gcode"), Uuid::new_v4()).unwrap();
        rollcall.say(429, "", Some(30));
        assert!(!slices.flush().await);
        assert!(!slices.flush().await);
        assert_eq!(rollcall.names().len(), 1);
    }

    #[tokio::test]
    async fn too_many_or_too_old_go_and_the_page_hears_of_it() {
        let dir = Dir::new();
        let slices = Slices::plain_for_tests(paired(&dir, "http://127.0.0.1:1")).unwrap();
        let pc = Uuid::new_v4();
        for n in 0..=MAX_KEPT {
            slices.add(slice(&format!("{n}.gcode")), pc).unwrap();
        }
        let status = slices.status();
        assert_eq!((status.waiting, files(&dir)), (MAX_KEPT, MAX_KEPT));
        assert!(status.dropped.unwrap().starts_with("0.gcode was dropped"));

        slices.clear();
        let now = Utc::now();
        let hours = chrono::Duration::hours;
        slices
            .add_at(slice("Old.gcode"), pc, now - hours(25))
            .unwrap();
        slices
            .add_at(slice("New.gcode"), pc, now - hours(23))
            .unwrap();
        // Nothing listens there.
        assert!(!slices.flush().await);
        let status = slices.status();
        assert_eq!((status.waiting, files(&dir)), (1, 1));
        assert_eq!(status.why, Some(reason::UNREACHABLE));
        assert!(status.dropped.unwrap().starts_with("Old.gcode was dropped"));
    }

    #[tokio::test]
    async fn unpairing_or_removing_a_computer_drops_them() {
        let dir = Dir::new();
        let store = paired(&dir, "http://127.0.0.1:1");
        let slices = Slices::plain_for_tests(store.clone()).unwrap();
        let (pc, mac) = (Uuid::new_v4(), Uuid::new_v4());
        slices.add(slice("Dragon.gcode"), pc).unwrap();
        slices.add(slice("Fox.gcode"), mac).unwrap();
        slices.clear_from(pc);
        assert_eq!((slices.status().waiting, files(&dir)), (1, 1));

        store.set_key(None).unwrap();
        // Forgotten while the connector was off.
        let slices = Slices::plain_for_tests(store).unwrap();
        assert_eq!((slices.status().waiting, files(&dir)), (0, 0));
        assert!(matches!(
            slices.add(slice("Owl.gcode"), mac),
            Err(AddError::NotPaired)
        ));
        assert_eq!(files(&dir), 0);
    }

    #[tokio::test]
    async fn run_sends_them_as_they_come() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let slices = Slices::plain_for_tests(paired(&dir, &rollcall.address)).unwrap();
        let stop = CancellationToken::new();
        let task = tokio::spawn(slices.clone().run(stop.clone()));
        for name in ["Dragon.gcode", "Fox.gcode"] {
            slices.add(slice(name), Uuid::new_v4()).unwrap();
            let sent = async {
                while slices.status().waiting > 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(5), sent)
                .await
                .expect("it was sent");
        }
        assert_eq!(rollcall.names(), ["Dragon.gcode", "Fox.gcode"]);
        stop.cancel();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn a_slice_goes_over_https_only() {
        let (dir, rollcall) = (Dir::new(), Rollcall::start().await);
        let slices = Slices::open(paired(&dir, &rollcall.address)).unwrap();
        slices.add(slice("Dragon.gcode"), Uuid::new_v4()).unwrap();
        assert!(!slices.flush().await);
        assert_eq!(slices.status().why, Some(reason::NOT_HTTPS));
        assert!(rollcall.names().is_empty());
    }
}
