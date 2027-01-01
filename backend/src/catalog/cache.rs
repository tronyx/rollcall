//! One file's feed (a source's, or the makers' product pages'): its
//! addresses, its copy on disk, the download and the reading of the JSON.

use super::{
    Corrections, Loaded, Parsed, Source, ofd::parse, rollcalldb::parse_rollcalldb,
    spoolmandb::parse_spoolmandb,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;

/// How old a copy can get before it's downloaded again.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The download, compressed, at most this big.
const MAX_DOWNLOAD: usize = 64 * 1024 * 1024;
/// And once unpacked.
const MAX_JSON: u64 = 256 * 1024 * 1024;

/// What a feed's file holds, and how it's read.
pub(super) trait Content: Copy + Send + Sync + 'static {
    /// As read from the file.
    type File: Send + 'static;
    /// As kept, with when it was downloaded.
    type Loaded: Send + Sync + 'static;
    /// For the log.
    fn label(self) -> &'static str;
    fn read(self, bytes: &[u8]) -> Result<Self::File>;
    /// How much is in it, for the log: "12 colors".
    fn count(file: &Self::File) -> String;
    fn keep(file: Self::File, fetched: SystemTime) -> Self::Loaded;
    fn fetched(loaded: &Self::Loaded) -> SystemTime;
}

impl Content for Source {
    type File = Parsed;
    type Loaded = Loaded;

    fn label(self) -> &'static str {
        Source::label(self)
    }

    fn read(self, bytes: &[u8]) -> Result<Parsed> {
        let none = |(e, s)| (e, s, Corrections::default());
        match self {
            Source::Ofd => parse(bytes).map(none),
            Source::SpoolmanDb => parse_spoolmandb(bytes).map(none),
            Source::Rollcall => parse_rollcalldb(bytes),
        }
    }

    fn count((entries, ..): &Parsed) -> String {
        format!("{} colors", entries.len())
    }

    fn keep((entries, mut status, corrections): Parsed, fetched: SystemTime) -> Loaded {
        status.entries = entries.len();
        status.fetched_at = Some(DateTime::<Utc>::from(fetched));
        Loaded {
            entries: Arc::new(entries),
            corrections,
            status,
            fetched,
        }
    }

    fn fetched(loaded: &Loaded) -> SystemTime {
        loaded.fetched
    }
}

/// One file's addresses, its copy on disk, and what's loaded from it.
pub(super) struct Feed<C: Content = Source> {
    pub(super) source: C,
    pub(super) urls: Vec<String>,
    pub(super) cache: PathBuf,
    pub(super) loaded: RwLock<Option<Arc<C::Loaded>>>,
    /// One download at a time.
    pub(super) refreshing: Mutex<()>,
}

impl<C: Content> Feed<C> {
    pub(super) fn new(source: C, urls: Vec<String>, cache: PathBuf) -> Self {
        Self {
            source,
            urls,
            cache,
            loaded: RwLock::new(None),
            refreshing: Mutex::new(()),
        }
    }

    pub(super) fn current(&self) -> Option<Arc<C::Loaded>> {
        self.loaded.read().expect("catalog lock").clone()
    }

    /// The catalog, loading it first if there's none yet. A stale copy is
    /// returned at once and refreshed in the background.
    pub(super) async fn get(self: Arc<Self>, client: reqwest::Client) -> Result<Arc<C::Loaded>> {
        if let Some(c) = self.current() {
            if age(C::fetched(&c)) > MAX_AGE {
                tokio::spawn(async move {
                    if let Err(e) = self.refresh(&client, false).await {
                        tracing::warn!(
                            "could not refresh the filament catalog ({}): {e:#}",
                            self.source.label()
                        );
                    }
                });
            }
            return Ok(c);
        }
        self.refresh(&client, true).await?;
        self.current()
            .ok_or_else(|| anyhow!("the filament catalog isn't loaded"))
    }

    /// Unpacks and reads a catalog: megabytes of JSON, so on a thread of
    /// its own rather than one that serves requests. Gives the bytes back.
    pub(super) async fn parse(&self, bytes: Vec<u8>) -> Result<(C::File, Vec<u8>)> {
        let source = self.source;
        tokio::task::spawn_blocking(move || source.read(&bytes).map(|c| (c, bytes)))
            .await
            .context("reading the catalog")?
    }

    /// Loads the cached copy if it's fresh (or `use_stale_cache` and there's
    /// nothing else), else downloads a new one.
    pub(super) async fn refresh(
        &self,
        client: &reqwest::Client,
        use_stale_cache: bool,
    ) -> Result<()> {
        let _one = self.refreshing.lock().await;
        // Someone else may have just finished.
        if self
            .current()
            .is_some_and(|c| age(C::fetched(&c)) <= MAX_AGE)
        {
            return Ok(());
        }
        let cache = self.cache.clone();
        let cached_at = tokio::fs::metadata(&cache)
            .await
            .and_then(|m| m.modified())
            .ok();
        if self.current().is_none()
            && let Some(at) = cached_at.filter(|at| age(*at) <= MAX_AGE)
        {
            let cached = match read_file(&cache).await {
                Ok(b) => self.parse(b).await,
                Err(e) => Err(e),
            };
            match cached {
                Ok((c, _)) => return self.set(c, at),
                Err(e) => tracing::warn!(
                    "ignoring the cached filament catalog ({}): {e:#}",
                    self.source.label()
                ),
            }
        }

        let mut errors = Vec::new();
        for url in &self.urls {
            let fetched = match download(client, url).await {
                Ok(b) => self.parse(b).await,
                Err(e) => Err(e),
            };
            match fetched {
                Ok((c, bytes)) => {
                    tracing::info!("loaded the filament catalog from {url}: {}", C::count(&c));
                    if let Err(e) = write_cache(&cache, &bytes).await {
                        tracing::warn!(
                            "could not keep the filament catalog at {}: {e:#}",
                            cache.display()
                        );
                    }
                    return self.set(c, SystemTime::now());
                }
                Err(e) => errors.push(format!("{url}: {e:#}")),
            }
        }
        // Nothing answered: an old copy is better than none.
        if self.current().is_none()
            && (use_stale_cache || cached_at.is_some())
            && let Some(at) = cached_at
            && let Ok(b) = read_file(&cache).await
            && let Ok((c, _)) = self.parse(b).await
        {
            tracing::warn!(
                "using an old copy of the filament catalog: {}",
                errors.join("; ")
            );
            return self.set(c, at);
        }
        bail!("{}", errors.join("; "))
    }

    pub(super) fn set(&self, file: C::File, fetched: SystemTime) -> Result<()> {
        *self.loaded.write().expect("catalog lock") = Some(Arc::new(C::keep(file, fetched)));
        Ok(())
    }
}

/// The bytes at `url`, or in the local file it names.
pub(super) async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return read_file(Path::new(url.strip_prefix("file://").unwrap_or(url))).await;
    }
    let mut res = client.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_DOWNLOAD {
            bail!("larger than {} MB", MAX_DOWNLOAD / 1024 / 1024);
        }
    }
    Ok(body)
}

fn age(t: SystemTime) -> Duration {
    SystemTime::now().duration_since(t).unwrap_or_default()
}

async fn read_file(path: &Path) -> Result<Vec<u8>> {
    tokio::fs::read(path)
        .await
        .with_context(|| format!("reading {}", path.display()))
}

async fn write_cache(path: &PathBuf, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(dir).await?;
    }
    let tmp = path.with_extension("tmp");
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, path).await?;
    Ok(())
}

/// Unpacks `bytes` if they're gzipped, and reads the JSON.
pub(super) fn read_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = Vec::new();
        GzDecoder::new(bytes)
            .take(MAX_JSON)
            .read_to_end(&mut text)
            .context("unpacking")?;
        serde_json::from_slice(&text)
    } else {
        serde_json::from_slice(bytes)
    }
    .context("reading the catalog")
}
