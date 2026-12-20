//! The log: how much goes in it, where it's written, how often a new file
//! starts and how many are kept, all changeable while Rollcall runs from
//! Settings › Logging.
//!
//! Rollcall logs to stderr, and to a new file each day (or hour, or week)
//! in `LOG_DIR` when it's set (the image sets /app/data/logs), so the log
//! outlives the container. `LOG_LEVEL`, `LOG_ROTATION` and `LOG_KEEP` give
//! the defaults; what's saved in Settings wins over the last two, and a
//! level picked there lasts a day. `RUST_LOG`, when set, decides the level
//! instead, as it always has.

pub mod mask;

use crate::{db::Db, error::AppResult, repo};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::{
    EnvFilter, Registry, fmt::MakeWriter, layer::SubscriberExt, reload, util::SubscriberInitExt,
};

/// How many log files are kept unless `LOG_KEEP` or Settings say otherwise.
pub const DEFAULT_KEEP: u32 = 14;
/// The most log files that can be kept.
pub const MAX_KEEP: u32 = 1000;
/// How long a level picked in Settings lasts before the default comes back.
pub const LEVEL_HOURS: i64 = 24;
/// Log files are `rollcall.<date>.log`.
const PREFIX: &str = "rollcall";
const SUFFIX: &str = "log";

/// How much goes in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// What Rollcall does, and what goes wrong.
    #[default]
    Normal,
    /// Also each request, and the steps of printer connections and other
    /// background work.
    Debug,
    /// Also what printers and other services send, cut short after 4 KB, with secrets masked.
    Verbose,
}

impl LogLevel {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "normal" => Some(Self::Normal),
            "debug" => Some(Self::Debug),
            "verbose" => Some(Self::Verbose),
            _ => None,
        }
    }

    /// Rollcall's own messages at the level; libraries stay quiet.
    fn directives(self) -> &'static str {
        match self {
            Self::Normal => "rollcall=info,tower_http=info",
            Self::Debug => "rollcall=debug,tower_http=debug",
            Self::Verbose => "rollcall=trace,tower_http=debug",
        }
    }
}

/// How often a new log file starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogRotation {
    Hourly,
    #[default]
    Daily,
    /// On Sunday at midnight UTC.
    Weekly,
}

impl LogRotation {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "hourly" => Some(Self::Hourly),
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    fn appender(self) -> tracing_appender::rolling::Rotation {
        use tracing_appender::rolling::Rotation;
        match self {
            Self::Hourly => Rotation::HOURLY,
            Self::Daily => Rotation::DAILY,
            Self::Weekly => Rotation::WEEKLY,
        }
    }
}

/// What the environment says about the log.
#[derive(Debug, Clone)]
pub struct LogEnv {
    /// `LOG_LEVEL`.
    pub level: LogLevel,
    /// `LOG_ROTATION`.
    pub rotation: LogRotation,
    /// `LOG_KEEP`.
    pub keep: u32,
    /// `RUST_LOG`, when it's set and makes sense: it decides the level.
    pub rust_log: Option<String>,
    /// `LOG_DIR`: where the files go. None logs to the console only.
    pub dir: Option<PathBuf>,
}

impl Default for LogEnv {
    fn default() -> Self {
        Self {
            level: LogLevel::default(),
            rotation: LogRotation::default(),
            keep: DEFAULT_KEEP,
            rust_log: None,
            dir: None,
        }
    }
}

impl LogEnv {
    /// Reads the environment, with what was wrong in it to log once the log
    /// is up. A value that makes no sense is left out and the default used.
    pub fn from_env() -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        let mut read = |name: &str| match crate::config::var(name) {
            Ok(v) => v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
            Err(e) => {
                problems.push(format!("{e:#}"));
                None
            }
        };
        let (level, rotation, keep, rust_log, dir) = (
            read("LOG_LEVEL"),
            read("LOG_ROTATION"),
            read("LOG_KEEP"),
            read("RUST_LOG"),
            read("LOG_DIR"),
        );
        let mut env = Self {
            dir: dir.map(PathBuf::from),
            ..Self::default()
        };
        if let Some(text) = level {
            match LogLevel::parse(&text) {
                Some(l) => env.level = l,
                None => problems.push(format!(
                    "LOG_LEVEL={text} isn't normal, debug or verbose; using normal"
                )),
            }
        }
        if let Some(text) = rotation {
            match LogRotation::parse(&text) {
                Some(r) => env.rotation = r,
                None => problems.push(format!(
                    "LOG_ROTATION={text} isn't hourly, daily or weekly; using daily"
                )),
            }
        }
        if let Some(text) = keep {
            match text.parse::<u32>() {
                Ok(n) if (1..=MAX_KEEP).contains(&n) => env.keep = n,
                _ => problems.push(format!(
                    "LOG_KEEP={text} isn't a whole number from 1 to {MAX_KEEP}; keeping {DEFAULT_KEEP}"
                )),
            }
        }
        if let Some(text) = rust_log {
            match EnvFilter::try_new(&text) {
                Ok(_) => env.rust_log = Some(text),
                Err(e) => problems.push(format!(
                    "RUST_LOG={text} doesn't make sense ({e}); using LOG_LEVEL instead"
                )),
            }
        }
        (env, problems)
    }
}

/// The log as Settings › Logging shows it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LoggingSettings {
    /// The level now.
    pub level: LogLevel,
    /// The level `LOG_LEVEL` sets, which a level picked here goes back to.
    pub default_level: LogLevel,
    /// When a level picked here goes back to `default_level`. Null when
    /// none is picked.
    pub level_until: Option<DateTime<Utc>>,
    /// True when `RUST_LOG` is set: it decides the level, which can't be
    /// changed here.
    pub rust_log: bool,
    /// How often a new file starts, as saved here. Null uses `default_rotation`.
    pub rotation: Option<LogRotation>,
    /// What `LOG_ROTATION` sets.
    pub default_rotation: LogRotation,
    /// How many files are kept, as saved here. Null uses `default_keep`.
    pub keep: Option<u32>,
    /// What `LOG_KEEP` sets.
    pub default_keep: u32,
    /// The folder the files are written to (`LOG_DIR`). Null when Rollcall
    /// logs only to the console.
    pub dir: Option<String>,
}

/// `PUT /api/admin/logging`: what to change; the rest stays.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateLoggingSettings {
    /// A level for the next day. The default level ends one picked before.
    pub level: Option<LogLevel>,
    /// Left out, it stays; null goes back to `LOG_ROTATION`.
    #[serde(default, deserialize_with = "crate::models::present")]
    pub rotation: Option<Option<LogRotation>>,
    /// Left out, it stays; null goes back to `LOG_KEEP`.
    #[serde(default, deserialize_with = "crate::models::present")]
    pub keep: Option<Option<u32>>,
}

#[derive(Default)]
struct State {
    /// A level picked in Settings, and when it ends.
    level: Option<(LogLevel, DateTime<Utc>)>,
    /// What Settings saved.
    rotation: Option<LogRotation>,
    keep: Option<u32>,
    /// The rotation the open file was started with; None before one is.
    open_rotation: Option<LogRotation>,
}

/// The most that's held for the file before it's open: what Rollcall logs
/// while it starts, until the saved settings are read.
const EARLY_BYTES: usize = 1 << 20;

/// Where the file layer writes: held in memory until the saved settings
/// say how to start the file, then the open file, which can be swapped for
/// one that starts new files at another rate.
enum Sink {
    Early(Vec<u8>),
    Open(NonBlocking),
}

#[derive(Clone)]
struct FileWriter(Arc<Mutex<Sink>>);

impl Default for FileWriter {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Sink::Early(Vec::new()))))
    }
}

impl FileWriter {
    fn lock(&self) -> std::sync::MutexGuard<'_, Sink> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One line on its way to the file.
enum FileWrite {
    Open(NonBlocking),
    Early(FileWriter),
}

impl std::io::Write for FileWrite {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Open(w) => w.write(buf),
            Self::Early(f) => match &mut *f.lock() {
                Sink::Early(held) => {
                    if held.len() + buf.len() <= EARLY_BYTES {
                        held.extend_from_slice(buf);
                    }
                    Ok(buf.len())
                }
                Sink::Open(w) => w.write(buf),
            },
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Open(w) => w.flush(),
            Self::Early(_) => Ok(()),
        }
    }
}

impl<'a> MakeWriter<'a> for FileWriter {
    type Writer = FileWrite;

    fn make_writer(&'a self) -> Self::Writer {
        match &*self.lock() {
            Sink::Open(w) => FileWrite::Open(w.clone()),
            Sink::Early(_) => FileWrite::Early(self.clone()),
        }
    }
}

/// The log's settings and the means to change them while Rollcall runs.
pub struct Logging {
    env: LogEnv,
    filter: Option<reload::Handle<EnvFilter, Registry>>,
    /// Present when the log goes to files.
    file: Option<FileWriter>,
    /// Writes out what's left of the open file when it's swapped or
    /// Rollcall stops.
    guard: Mutex<Option<WorkerGuard>>,
    state: Mutex<State>,
}

impl Logging {
    /// Sets up the log for the whole program, from the environment. Call it
    /// once, before anything logs; hold a [`Flush`] until the end. The file
    /// starts when [`Logging::load`] has read the saved settings; until
    /// then its lines wait in memory.
    pub fn init() -> Arc<Self> {
        let (env, problems) = LogEnv::from_env();
        let start = match &env.rust_log {
            Some(text) => EnvFilter::new(text),
            None => EnvFilter::new(env.level.directives()),
        };
        let (filter, handle) = reload::Layer::new(start);
        let stderr = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
        let file = env.dir.as_ref().map(|_| FileWriter::default());
        let file_layer = file.clone().map(|w| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(w)
        });
        tracing_subscriber::registry()
            .with(filter)
            .with(stderr)
            .with(file_layer)
            .init();
        let logging = Arc::new(Self {
            env,
            filter: Some(handle),
            file,
            guard: Mutex::new(None),
            state: Mutex::new(State::default()),
        });
        for p in problems {
            tracing::warn!("{p}");
        }
        logging
    }

    /// Settings from `env` that write nothing: for tests, and anything else
    /// that doesn't own the program's log.
    pub fn detached(env: LogEnv) -> Arc<Self> {
        Arc::new(Self {
            env,
            filter: None,
            file: None,
            guard: Mutex::new(None),
            state: Mutex::new(State::default()),
        })
    }

    /// Like `init` without taking over the program's log: for tests of the
    /// files.
    #[cfg(test)]
    fn writing(env: LogEnv) -> Arc<Self> {
        Arc::new(Self {
            file: env.dir.as_ref().map(|_| FileWriter::default()),
            env,
            filter: None,
            guard: Mutex::new(None),
            state: Mutex::new(State::default()),
        })
    }

    /// Reads what Settings saved, once the database is open (and again
    /// after a restore), then starts the file and keeps files by it. If it
    /// can't be read, the environment's settings are used.
    pub async fn load(&self, pool: &Db) {
        let (rotation, keep) = match repo::logging::saved(pool).await {
            Ok(saved) => saved,
            Err(e) => {
                tracing::warn!("couldn't read the saved log settings: {e}");
                (None, None)
            }
        };
        self.apply_saved(rotation, keep);
        self.sweep();
    }

    fn apply_saved(&self, rotation: Option<LogRotation>, keep: Option<u32>) {
        {
            let mut st = self.lock();
            st.rotation = rotation;
            st.keep = keep;
        }
        self.open_file();
        self.prune();
    }

    /// Every minute: a level picked in Settings ends when its day is up,
    /// and files beyond the number kept go.
    pub fn spawn(self: &Arc<Self>) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                me.expire(Utc::now());
                let pruned = me.clone();
                let _ = tokio::task::spawn_blocking(move || pruned.prune()).await;
            }
        });
    }

    pub fn settings(&self) -> LoggingSettings {
        self.settings_at(Utc::now())
    }

    fn settings_at(&self, now: DateTime<Utc>) -> LoggingSettings {
        self.expire(now);
        let st = self.lock();
        LoggingSettings {
            level: st.level.map_or(self.env.level, |(l, _)| l),
            default_level: self.env.level,
            level_until: st.level.map(|(_, until)| until),
            rust_log: self.env.rust_log.is_some(),
            rotation: st.rotation,
            default_rotation: self.env.rotation,
            keep: st.keep,
            default_keep: self.env.keep,
            dir: self.env.dir.as_ref().map(|d| d.display().to_string()),
        }
    }

    /// Whether a level can be picked here: not while `RUST_LOG` decides it.
    pub fn check_level(&self) -> Result<(), String> {
        match self.env.rust_log {
            Some(_) => {
                Err("RUST_LOG is set, so it decides the level. Remove it to pick one here.".into())
            }
            None => Ok(()),
        }
    }

    /// Sets the level for the next day; the default level ends one picked
    /// before. Refused while `RUST_LOG` decides it.
    pub fn set_level(&self, level: LogLevel) -> Result<(), String> {
        self.set_level_at(level, Utc::now())
    }

    fn set_level_at(&self, level: LogLevel, now: DateTime<Utc>) -> Result<(), String> {
        self.check_level()?;
        self.lock().level =
            (level != self.env.level).then(|| (level, now + Duration::hours(LEVEL_HOURS)));
        self.apply(level);
        Ok(())
    }

    /// Saves how often a new file starts and how many are kept (None uses
    /// the environment's), and goes by them from now on.
    pub async fn set_files(
        &self,
        pool: &Db,
        rotation: Option<LogRotation>,
        keep: Option<u32>,
    ) -> AppResult<()> {
        repo::logging::save(pool, rotation, keep).await?;
        self.apply_saved(rotation, keep);
        Ok(())
    }

    /// Zips the log files, oldest first, into a file beside them for the
    /// caller to send and delete. None without a log folder.
    pub fn zip_file(&self) -> Option<anyhow::Result<PathBuf>> {
        let dir = self.env.dir.as_ref()?;
        let path = dir.join(format!("{ZIP_PREFIX}{}.zip", uuid::Uuid::now_v7()));
        Some(match zip_logs(dir, &path) {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        })
    }

    /// Writes out what's waiting for the file, starting it if it isn't
    /// yet, so nothing is lost when Rollcall stops.
    pub fn finish(&self) {
        let early = self
            .file
            .as_ref()
            .is_some_and(|f| matches!(&*f.lock(), Sink::Early(_)));
        if early {
            self.open_file();
        }
        let guard = self.guard.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(guard);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ends a picked level whose day is up.
    fn expire(&self, now: DateTime<Utc>) {
        let ended = {
            let mut st = self.lock();
            match st.level {
                Some((_, until)) if until <= now => {
                    st.level = None;
                    true
                }
                _ => false,
            }
        };
        if ended {
            self.apply(self.env.level);
            tracing::info!("the log level picked in Settings ended; back to the default");
        }
    }

    fn apply(&self, level: LogLevel) {
        if let Some(handle) = &self.filter
            && self.env.rust_log.is_none()
            && let Err(e) = handle.reload(EnvFilter::new(level.directives()))
        {
            eprintln!("couldn't change the log level: {e}");
        }
    }

    fn rotation(&self) -> LogRotation {
        self.lock().rotation.unwrap_or(self.env.rotation)
    }

    fn keep(&self) -> u32 {
        self.lock().keep.unwrap_or(self.env.keep)
    }

    /// Starts writing a file at the rotation in force, unless one with it is
    /// open already. If it can't, the file open before stays.
    fn open_file(&self) {
        let (Some(file), Some(dir)) = (&self.file, &self.env.dir) else {
            return;
        };
        let rotation = self.rotation();
        if self.lock().open_rotation == Some(rotation) {
            return;
        }
        match tracing_appender::rolling::Builder::new()
            .rotation(rotation.appender())
            .filename_prefix(PREFIX)
            .filename_suffix(SUFFIX)
            .build(dir)
        {
            Ok(appender) => {
                let (mut writer, guard) = tracing_appender::non_blocking(appender);
                {
                    let mut sink = file.lock();
                    if let Sink::Early(held) = &*sink
                        && !held.is_empty()
                    {
                        let _ = std::io::Write::write_all(&mut writer, held);
                    }
                    *sink = Sink::Open(writer);
                }
                // The file before is written out as its guard goes.
                let old = self
                    .guard
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .replace(guard);
                drop(old);
                self.lock().open_rotation = Some(rotation);
            }
            Err(e) => tracing::warn!("can't write logs to {}: {e}", dir.display()),
        }
    }

    fn prune(&self) {
        if let Some(dir) = &self.env.dir {
            let open = self
                .lock()
                .open_rotation
                .map(|r| current_name(r, Utc::now()));
            prune(dir, self.keep() as usize, open.as_deref());
        }
    }

    /// Deletes zips a download left behind when Rollcall stopped during it.
    fn sweep(&self) {
        let Some(dir) = &self.env.dir else { return };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(ZIP_PREFIX))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Held until Rollcall stops, so the last lines reach the log file.
pub struct Flush(pub Arc<Logging>);

impl Drop for Flush {
    fn drop(&mut self) {
        self.0.finish();
    }
}

/// The start of a download's zip in the log folder, which no log file has.
const ZIP_PREFIX: &str = ".rollcall-logs-";

/// The name of the file the appender writes to at `now`: it names a file
/// by the hour, the day, or the Sunday the week started on, in UTC.
fn current_name(rotation: LogRotation, now: DateTime<Utc>) -> String {
    use chrono::Datelike;
    let date = match rotation {
        LogRotation::Hourly => now.format("%Y-%m-%d-%H").to_string(),
        LogRotation::Daily => now.format("%Y-%m-%d").to_string(),
        LogRotation::Weekly => (now.date_naive()
            - chrono::Days::new(now.weekday().num_days_from_sunday().into()))
        .format("%Y-%m-%d")
        .to_string(),
    };
    format!("{PREFIX}.{date}.{SUFFIX}")
}

/// `rollcall.YYYY-MM-DD.log` or `rollcall.YYYY-MM-DD-HH.log`: the files
/// the appender makes, and no others.
fn is_log_name(name: &str) -> bool {
    let Some(date) = name
        .strip_prefix(PREFIX)
        .and_then(|n| n.strip_prefix('.'))
        .and_then(|n| n.strip_suffix(SUFFIX))
        .and_then(|n| n.strip_suffix('.'))
    else {
        return false;
    };
    let shape = match date.len() {
        10 => "dddd-dd-dd",
        13 => "dddd-dd-dd-dd",
        _ => return false,
    };
    date.bytes().zip(shape.bytes()).all(|(c, s)| match s {
        b'd' => c.is_ascii_digit(),
        _ => c == s,
    })
}

/// The log files in `dir`.
fn log_files(dir: &Path) -> Vec<(PathBuf, String, std::time::SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            let name = entry.file_name().into_string().ok()?;
            (meta.is_file() && is_log_name(&name)).then(|| {
                (
                    entry.path(),
                    name,
                    meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                )
            })
        })
        .collect()
}

/// Deletes all but the newest `keep` log files, never the one named `open`
/// (the file being written, which counts among them); how many went.
pub fn prune(dir: &Path, keep: usize, open: Option<&str>) -> usize {
    let mut files = log_files(dir);
    // The open file first, then the newest, by when each was last written.
    files.sort_by(|a, b| {
        let open_first = (Some(b.1.as_str()) == open).cmp(&(Some(a.1.as_str()) == open));
        open_first.then(b.2.cmp(&a.2)).then_with(|| b.1.cmp(&a.1))
    });
    let mut gone = 0;
    for (path, _, _) in files.iter().skip(keep.max(1)) {
        match std::fs::remove_file(path) {
            Ok(()) => gone += 1,
            Err(e) => tracing::warn!("couldn't delete the old log {}: {e}", path.display()),
        }
    }
    gone
}

fn zip_logs(dir: &Path, to: &Path) -> anyhow::Result<()> {
    let mut files = log_files(dir);
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let out = std::io::BufWriter::new(std::fs::File::create(to)?);
    let mut zip = zip::ZipWriter::new(out);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for (path, name, _) in files {
        // One deleted since it was listed is left out.
        let Ok(mut f) = std::fs::File::open(&path) else {
            continue;
        };
        zip.start_file(name, options)?;
        std::io::copy(&mut f, &mut zip)?;
    }
    std::io::Write::flush(&mut zip.finish()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("rollcall-logs-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_picked_level_ends_after_a_day() {
        let logging = Logging::detached(LogEnv::default());
        let t0 = Utc::now();
        logging.set_level_at(LogLevel::Debug, t0).unwrap();
        let s = logging.settings_at(t0 + Duration::hours(23));
        assert_eq!(s.level, LogLevel::Debug);
        assert_eq!(s.level_until, Some(t0 + Duration::hours(24)));
        let s = logging.settings_at(t0 + Duration::hours(24));
        assert_eq!(s.level, LogLevel::Normal);
        assert_eq!(s.level_until, None);
    }

    #[test]
    fn the_newest_files_are_kept() {
        let d = dir();
        let now = std::time::SystemTime::now();
        for (i, name) in [
            "rollcall.2026-12-17.log",
            "rollcall.2026-12-18.log",
            "rollcall.2026-12-19-05.log",
            "rollcall.2026-12-20.log",
        ]
        .iter()
        .enumerate()
        {
            let f = std::fs::File::create(d.join(name)).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(3600 * (4 - i as u64)))
                .unwrap();
        }
        std::fs::write(d.join("notes.txt"), "kept").unwrap();
        assert_eq!(prune(&d, 2, None), 2);
        let mut left: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "notes.txt",
                "rollcall.2026-12-19-05.log",
                "rollcall.2026-12-20.log"
            ]
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Names of the files in `d`, sorted.
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    /// A log file `days` days old, by name and by when it was last written.
    fn old_file(d: &Path, days: i64) -> String {
        let name = format!(
            "rollcall.{}.log",
            (Utc::now() - Duration::days(days)).format("%Y-%m-%d")
        );
        let f = std::fs::File::create(d.join(&name)).unwrap();
        f.set_modified(
            std::time::SystemTime::now() - std::time::Duration::from_secs(86_400 * days as u64),
        )
        .unwrap();
        name
    }

    #[test]
    fn a_saved_keep_larger_than_the_environments_survives_a_restart() {
        let d = dir();
        for days in 1..=20 {
            old_file(&d, days);
        }
        let logging = Logging::writing(LogEnv {
            rotation: LogRotation::Hourly,
            dir: Some(d.clone()),
            ..LogEnv::default()
        });
        // Nothing is opened or deleted before the saved settings are read.
        assert_eq!(names(&d).len(), 20);
        logging.apply_saved(Some(LogRotation::Daily), Some(100));
        let left = names(&d);
        // The 20 old files and today's, and no hourly file.
        assert_eq!(left.len(), 21, "{left:?}");
        assert!(
            left.iter()
                .all(|n| n.len() == "rollcall.2026-12-20.log".len()),
            "{left:?}"
        );
        logging.finish();
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn lines_before_the_settings_are_read_reach_the_file() {
        let d = dir();
        let logging = Logging::writing(LogEnv {
            dir: Some(d.clone()),
            ..LogEnv::default()
        });
        let file = logging.file.clone().unwrap();
        std::io::Write::write_all(&mut file.make_writer(), b"early line\n").unwrap();
        logging.apply_saved(None, None);
        logging.finish();
        let text =
            std::fs::read_to_string(d.join(current_name(LogRotation::Daily, Utc::now()))).unwrap();
        assert_eq!(text, "early line\n");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_open_file_is_never_pruned() {
        let d = dir();
        // This week's file, written to last, then three newer daily files.
        let week = current_name(LogRotation::Weekly, Utc::now());
        let f = std::fs::File::create(d.join(&week)).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(86_400 * 30))
            .unwrap();
        for days in 1..=3 {
            old_file(&d, days);
        }
        let logging = Logging::writing(LogEnv {
            dir: Some(d.clone()),
            ..LogEnv::default()
        });
        logging.apply_saved(None, None);
        // Weekly, keeping 3: the appender writes on to this week's file,
        // the oldest by when it was last written.
        logging.apply_saved(Some(LogRotation::Weekly), Some(3));
        assert!(names(&d).contains(&week), "{:?}", names(&d));
        assert_eq!(names(&d).len(), 3, "{:?}", names(&d));
        logging.finish();
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_file_being_written_is_named_as_the_appender_names_it() {
        // A Wednesday afternoon: its week started on Sunday the 20th.
        let wed: DateTime<Utc> = "2026-12-23T15:30:00Z".parse().unwrap();
        assert_eq!(
            current_name(LogRotation::Weekly, wed),
            "rollcall.2026-12-20.log"
        );
        assert_eq!(
            current_name(LogRotation::Daily, wed),
            "rollcall.2026-12-23.log"
        );
        assert_eq!(
            current_name(LogRotation::Hourly, wed),
            "rollcall.2026-12-23-15.log"
        );
        let sun: DateTime<Utc> = "2026-12-20T00:00:00Z".parse().unwrap();
        assert_eq!(
            current_name(LogRotation::Weekly, sun),
            "rollcall.2026-12-20.log"
        );
    }

    #[test]
    fn prune_keeps_the_open_file_even_when_its_oldest() {
        let d = dir();
        let oldest = old_file(&d, 9);
        for days in 1..=4 {
            old_file(&d, days);
        }
        assert_eq!(prune(&d, 3, Some(&oldest)), 2);
        let left = names(&d);
        assert!(left.contains(&oldest), "{left:?}");
        assert_eq!(left.len(), 3, "{left:?}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn only_dated_log_files_count() {
        for (name, ok) in [
            ("rollcall.2026-12-20.log", true),
            ("rollcall.2026-12-20-05.log", true),
            ("rollcall.log", false),
            ("rollcall.old.log", false),
            ("rollcall.2026-12-20.log.gz", false),
            ("rollcall.2026-1x-20.log", false),
            (".rollcall-logs-1.zip", false),
        ] {
            assert_eq!(is_log_name(name), ok, "{name}");
        }
    }

    #[test]
    fn the_zip_is_a_file_that_goes_when_read() {
        let d = dir();
        std::fs::write(d.join("rollcall.2026-12-20.log"), "a line\n").unwrap();
        let logging = Logging::detached(LogEnv {
            dir: Some(d.clone()),
            ..LogEnv::default()
        });
        let zipped = logging.zip_file().unwrap().unwrap();
        assert!(zipped.starts_with(&d));
        let z = zip::ZipArchive::new(std::fs::File::open(&zipped).unwrap()).unwrap();
        assert_eq!(z.len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn bad_environment_values_fall_back() {
        assert_eq!(LogLevel::parse(" Debug "), Some(LogLevel::Debug));
        assert_eq!(LogLevel::parse("loud"), None);
        assert_eq!(LogRotation::parse("WEEKLY"), Some(LogRotation::Weekly));
        assert_eq!(LogRotation::parse("monthly"), None);
    }
}
