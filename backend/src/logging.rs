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

use crate::{db::Db, error::AppResult, repo};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::{
    EnvFilter, Registry,
    fmt::{MakeWriter, writer::OptionalWriter},
    layer::SubscriberExt,
    reload,
    util::SubscriberInitExt,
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
    /// Also what printers and other services send, in full.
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
    /// The rotation the open file was started with.
    open_rotation: Option<LogRotation>,
}

/// The log file being written, which can be swapped for one that starts new
/// files at another rate.
#[derive(Clone, Default)]
struct FileWriter(Arc<RwLock<Option<NonBlocking>>>);

impl<'a> MakeWriter<'a> for FileWriter {
    type Writer = OptionalWriter<NonBlocking>;

    fn make_writer(&'a self) -> Self::Writer {
        match self.0.read().ok().and_then(|w| w.clone()) {
            Some(w) => OptionalWriter::some(w),
            None => OptionalWriter::none(),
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
    /// once, before anything logs; hold a [`Flush`] until the end.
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
        logging.open_file();
        for p in problems {
            tracing::warn!("{p}");
        }
        logging.prune();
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

    /// Reads what Settings saved, once the database is open, and starts
    /// files and keeps them by it.
    pub async fn load(&self, pool: &Db) {
        match repo::logging::saved(pool).await {
            Ok((rotation, keep)) => {
                {
                    let mut st = self.lock();
                    st.rotation = rotation;
                    st.keep = keep;
                }
                self.open_file();
                self.prune();
            }
            Err(e) => tracing::warn!("couldn't read the saved log settings: {e}"),
        }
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

    /// Sets the level for the next day; the default level ends one picked
    /// before. Refused while `RUST_LOG` decides it.
    pub fn set_level(&self, level: LogLevel) -> Result<(), String> {
        self.set_level_at(level, Utc::now())
    }

    fn set_level_at(&self, level: LogLevel, now: DateTime<Utc>) -> Result<(), String> {
        if self.env.rust_log.is_some() {
            return Err(
                "RUST_LOG is set, so it decides the level. Remove it to pick one here.".into(),
            );
        }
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
        {
            let mut st = self.lock();
            st.rotation = rotation;
            st.keep = keep;
        }
        self.open_file();
        self.prune();
        Ok(())
    }

    /// Zips the log files into memory, oldest first.
    pub fn zip(&self) -> Option<anyhow::Result<Vec<u8>>> {
        let dir = self.env.dir.as_ref()?;
        Some(zip_logs(dir))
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
                let (writer, guard) = tracing_appender::non_blocking(appender);
                *file.0.write().unwrap_or_else(|e| e.into_inner()) = Some(writer);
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
            prune(dir, self.keep() as usize);
        }
    }
}

/// Held until Rollcall stops, so the last lines reach the log file.
pub struct Flush(pub Arc<Logging>);

impl Drop for Flush {
    fn drop(&mut self) {
        let guard = self
            .0
            .guard
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(guard);
    }
}

/// The log files in `dir`: `rollcall.<date>.log`.
fn log_files(dir: &Path) -> Vec<(PathBuf, String, std::time::SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            let name = entry.file_name().into_string().ok()?;
            (meta.is_file()
                && name.starts_with(&format!("{PREFIX}."))
                && name.ends_with(&format!(".{SUFFIX}")))
            .then(|| {
                (
                    entry.path(),
                    name,
                    meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                )
            })
        })
        .collect()
}

/// Deletes all but the newest `keep` log files; how many went.
pub fn prune(dir: &Path, keep: usize) -> usize {
    let mut files = log_files(dir);
    // Newest first, by when each was last written.
    files.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));
    let mut gone = 0;
    for (path, _, _) in files.iter().skip(keep.max(1)) {
        match std::fs::remove_file(path) {
            Ok(()) => gone += 1,
            Err(e) => tracing::warn!("couldn't delete the old log {}: {e}", path.display()),
        }
    }
    gone
}

fn zip_logs(dir: &Path) -> anyhow::Result<Vec<u8>> {
    let mut files = log_files(dir);
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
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
    Ok(zip.finish()?.into_inner())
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
        assert_eq!(prune(&d, 2), 2);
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

    #[test]
    fn bad_environment_values_fall_back() {
        assert_eq!(LogLevel::parse(" Debug "), Some(LogLevel::Debug));
        assert_eq!(LogLevel::parse("loud"), None);
        assert_eq!(LogRotation::parse("WEEKLY"), Some(LogRotation::Weekly));
        assert_eq!(LogRotation::parse("monthly"), None);
    }
}
