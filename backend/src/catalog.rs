//! The community filament catalog, searched in memory to fill in a new
//! spool. It has three sources, all MIT licensed:
//!
//! - the Open Filament Database (<https://openfilamentdatabase.org>), read
//!   from its daily `all.json.gz` build,
//! - SpoolmanDB (<https://github.com/Donkie/SpoolmanDB>), read from its
//!   compiled `filaments.json`. Only the data file is used; Rollcall doesn't
//!   talk to Spoolman, and
//! - the Rollcall Filament Database (<https://github.com/tronyx/rollcalldb>):
//!   filaments the other two lack (additions), and fixes to their records
//!   (corrections).
//!
//! Each file is downloaded when someone first searches, kept on disk
//! (`CATALOG_CACHE`, `SPOOLMANDB_CACHE`, `ROLLCALLDB_CACHE`), and refreshed
//! in the background once a day. If no address answers, the last copy is
//! used, and a search works as long as one source has loaded. A color in
//! two sources shows once: the first one's entry (the Open Filament
//! Database, then SpoolmanDB, then an addition), with gaps filled in from
//! the others. Another named product line in the same color ("PLA Matte"
//! and "PLA Silk" in Black) is a color of its own. Corrections that rename
//! a record (brand, material, product line or color) apply before colors
//! are matched; the others apply to the entry shown, over every source.

use crate::{
    config::CatalogConfig,
    materials,
    models::{Finish, MAX_COLORS, MultiColor},
    scraper::brands::BrandIndex,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, RwLock, Weak},
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;

/// How old a copy can get before it's downloaded again.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The download, compressed, at most this big.
const MAX_DOWNLOAD: usize = 64 * 1024 * 1024;
/// And once unpacked.
const MAX_JSON: u64 = 256 * 1024 * 1024;

/// Where an entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogSource)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The Open Filament Database.
    Ofd,
    SpoolmanDb,
    /// The Rollcall Filament Database: what the other two lack, and fixes
    /// to their records.
    Rollcall,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Ofd => "Open Filament Database",
            Source::SpoolmanDb => "SpoolmanDB",
            Source::Rollcall => "Rollcall Filament Database",
        }
    }
}

/// One color of one filament, with the spool sizes it comes in.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogEntry)]
pub struct Entry {
    /// The source's id for this color (SpoolmanDB's start with `spoolmandb:`).
    pub id: String,
    pub source: Source,
    pub brand_name: String,
    pub material_code: String,
    pub product_name: String,
    pub color_name: String,
    /// The first color, or the only one.
    pub color_hex: Option<String>,
    /// Every color in order, for a filament of several.
    pub color_hexes: Vec<String>,
    /// How several colors are carried, when the source says or the name does.
    pub multi_color: Option<MultiColor>,
    /// How it looks printed: what the source says, else what the name does.
    pub finish: Option<Finish>,
    pub nozzle_temp_min_c: Option<i32>,
    pub nozzle_temp_max_c: Option<i32>,
    pub bed_temp_min_c: Option<i32>,
    pub bed_temp_max_c: Option<i32>,
    pub print_speed_min_mm_s: Option<i32>,
    pub print_speed_max_mm_s: Option<i32>,
    pub drying_temp_c: Option<i32>,
    pub drying_time_min: Option<i32>,
    pub density_g_cm3: Option<f64>,
    /// HueForge transmission distance, in mm.
    pub td_value: Option<f64>,
    pub discontinued: bool,
    pub sizes: Vec<Size>,
    /// Lowercase brand, material, product and color, for searching.
    #[serde(skip)]
    haystack: String,
    /// See [`match_key`]. An Open Filament Database color also has the
    /// key with its product line, which is how SpoolmanDB names colors
    /// ("PolyLite Blue").
    #[serde(skip)]
    keys: Vec<String>,
    /// The material as the keys use it: the source's own name for it (its
    /// code, for SpoolmanDB).
    #[serde(skip)]
    key_material: String,
    /// See [`product_line`]. SpoolmanDB names no line: its product is the
    /// material.
    #[serde(skip)]
    line: String,
}

impl Entry {
    /// Sets what it's searched and matched by from its names.
    fn index(&mut self) {
        let (brand, material, product, color) = (
            &self.brand_name,
            &self.key_material,
            &self.product_name,
            &self.color_name,
        );
        match self.source {
            // SpoolmanDB has no product line: its material name stands in.
            Source::SpoolmanDb => {
                self.haystack =
                    format!("{brand} {product} {} {color}", self.material_code).to_lowercase();
                self.keys = spoolmandb_keys(brand, material, product, color);
                self.line = String::new();
            }
            Source::Ofd | Source::Rollcall => {
                self.haystack = format!("{brand} {material} {product} {color}").to_lowercase();
                self.keys = ofd_keys(brand, material, product, color);
                self.line = product_line(product, brand, &self.material_code);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogSize)]
pub struct Size {
    pub weight_g: f64,
    pub diameter_mm: f64,
    /// The empty spool's weight, when known.
    pub tare_g: Option<f64>,
    pub discontinued: bool,
    /// The id of the record in another source this size comes from, when
    /// the entry's own record doesn't list it. A correction naming the
    /// entry's `id` can't change it.
    pub from_id: Option<String>,
    /// The box's barcodes (EAN-13, a UPC-A as its EAN), as Rollcall keeps a
    /// scanned code. A code another entry of the source also carries isn't
    /// listed: it doesn't say which filament it is.
    pub barcodes: Vec<String>,
    /// Those codes another entry also carries: a scan still finds each.
    #[serde(skip)]
    shared_barcodes: Vec<String>,
}

/// What `GET /api/catalog` answers.
#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub results: Vec<Entry>,
    /// The first source that loaded.
    pub status: Status,
    /// Every source that loaded, in order.
    pub sources: Vec<Status>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogStatus)]
pub struct Status {
    pub source: Source,
    /// "Open Filament Database", "SpoolmanDB" or "Rollcall Filament Database".
    pub name: &'static str,
    /// The catalog's own version, like `2026.11.28`.
    pub version: Option<String>,
    pub generated_at: Option<String>,
    /// When this copy was downloaded.
    pub fetched_at: Option<DateTime<Utc>>,
    /// The number of colors.
    pub entries: usize,
}

struct Loaded {
    entries: Arc<Vec<Entry>>,
    /// The Rollcall Filament Database's fixes to the other sources' records.
    corrections: Corrections,
    status: Status,
    fetched: SystemTime,
}

/// What one source's file holds.
type Parsed = (Vec<Entry>, Status, Corrections);

/// The loaded sources with renames applied, kept until one of them is
/// loaded again.
struct View {
    /// What it was made from.
    from: Vec<Arc<Loaded>>,
    /// Each source's entries, renamed where a correction says.
    entries: Vec<Arc<Vec<Entry>>>,
    /// The other corrections, by the id of the record they fix.
    specs: HashMap<String, Fields>,
    /// The records in `specs`, with their source and product line, by each
    /// key of theirs: how a hit finds the correction to its color's record
    /// in another source, one its words didn't match. A key two records of
    /// one source share (the same color name in two product lines) isn't
    /// listed: it doesn't say which color it is.
    spec_keys: HashMap<String, Vec<(Source, String, String)>>,
    /// Where each box barcode is: the source, the entry and each size.
    barcodes: HashMap<String, Vec<(usize, usize, usize)>>,
}

impl View {
    fn new(from: Vec<Arc<Loaded>>) -> Self {
        let mut identity: HashMap<String, Fields> = HashMap::new();
        let mut specs: HashMap<String, Fields> = HashMap::new();
        for c in &from {
            for (id, f) in &c.corrections.identity {
                identity
                    .entry(id.clone())
                    .or_default()
                    .extend(f.iter().cloned());
            }
            for (id, f) in &c.corrections.specs {
                specs
                    .entry(id.clone())
                    .or_default()
                    .extend(f.iter().cloned());
            }
        }
        let entries: Vec<Arc<Vec<Entry>>> = from
            .iter()
            .map(|c| {
                if !c.entries.iter().any(|e| identity.contains_key(&e.id)) {
                    return c.entries.clone();
                }
                let mut list = (*c.entries).clone();
                for e in &mut list {
                    if let Some(f) = identity.get(&e.id) {
                        apply(e, f);
                    }
                }
                Arc::new(list)
            })
            .collect();
        let mut spec_keys: HashMap<String, Vec<(Source, String, String)>> = HashMap::new();
        if !specs.is_empty() {
            let all = || entries.iter().flat_map(|l| l.iter());
            for e in all().filter(|e| specs.contains_key(&e.id)) {
                for k in &e.keys {
                    spec_keys.entry(k.clone()).or_default().push((
                        e.source,
                        e.id.clone(),
                        e.line.clone(),
                    ));
                }
            }
            // How many records of each source carry each of those keys.
            let mut carried: HashMap<(&str, Source), usize> = HashMap::new();
            for e in all() {
                for k in e.keys.iter().filter(|k| spec_keys.contains_key(*k)) {
                    *carried.entry((k.as_str(), e.source)).or_default() += 1;
                }
            }
            let ambiguous: Vec<String> = carried
                .into_iter()
                .filter(|(_, n)| *n > 1)
                .map(|((k, _), _)| k.to_string())
                .collect();
            for k in ambiguous {
                spec_keys.remove(&k);
            }
        }
        let mut barcodes: HashMap<String, Vec<(usize, usize, usize)>> = HashMap::new();
        for (i, list) in entries.iter().enumerate() {
            for (j, e) in list.iter().enumerate() {
                for (k, size) in e.sizes.iter().enumerate() {
                    for code in size.barcodes.iter().chain(&size.shared_barcodes) {
                        // Each size with it: one filament can carry a code on two.
                        barcodes.entry(code.clone()).or_default().push((i, j, k));
                    }
                }
            }
        }
        Self {
            from,
            entries,
            specs,
            spec_keys,
            barcodes,
        }
    }

    /// The entries carrying a box barcode, each with the size that does,
    /// as a search shows them: filled in from the same color's records in
    /// the other sources, and corrected.
    fn by_barcode(&self, code: &str) -> Vec<(Entry, Size)> {
        let Some(at) = self.barcodes.get(code) else {
            return Vec::new();
        };
        let mut found: Vec<(Entry, Size)> = Vec::new();
        for &(i, j, k) in at {
            let Some(own) = self.entries.get(i).and_then(|l| l.get(j)) else {
                continue;
            };
            let Some(s) = own.sizes.get(k) else {
                continue;
            };
            let (w, d) = (s.weight_g, s.diameter_mm);
            // Its records in every source, in the order a search joins them:
            // once one with a product line has joined, only that line can.
            let mut line = own.line.as_str();
            let mut records: Vec<&Entry> = Vec::new();
            for r in self.entries.iter().flat_map(|l| l.iter()) {
                let joins = std::ptr::eq(r, own)
                    || (r.keys.iter().any(|k| own.keys.contains(k)) && same_line(line, &r.line));
                if joins {
                    if line.is_empty() {
                        line = &r.line;
                    }
                    records.push(r);
                }
            }
            let mut e = records[0].clone();
            for r in &records[1..] {
                fill_in(&mut e, r);
            }
            self.correct(&mut e, &records, line);
            let Some(size) = e
                .sizes
                .iter()
                .find(|s| s.weight_g == w && s.diameter_mm == d)
                .cloned()
            else {
                continue;
            };
            // Two sources' records of one color with the code are one match.
            if !found.iter().any(|(f, s)| {
                f.id == e.id && (s.weight_g, s.diameter_mm) == (size.weight_g, size.diameter_mm)
            }) {
                found.push((e, size));
            }
        }
        found
    }

    /// Applies the corrections to a hit's records: the same color's record
    /// in another source, one the hit didn't join, is found by its keys.
    /// Corrections win over every source; the shown record's own last.
    fn correct(&self, e: &mut Entry, records: &[&Entry], line: &str) {
        if self.specs.is_empty() {
            return;
        }
        let mut ids: Vec<&str> = Vec::new();
        for r in records {
            // Only the same color's record in another source, and not
            // another product line's.
            let by_key = r
                .keys
                .iter()
                .filter_map(|k| self.spec_keys.get(k))
                .flatten()
                .filter(|(source, _, l)| *source != r.source && same_line(line, l))
                .map(|(_, id, _)| id);
            for id in std::iter::once(&r.id).chain(by_key) {
                if !ids.contains(&id.as_str()) {
                    ids.push(id);
                }
            }
        }
        for id in ids.iter().rev() {
            if let Some(f) = self.specs.get(*id) {
                apply(e, f);
            }
        }
    }

    fn is_of(&self, loaded: &[Arc<Loaded>]) -> bool {
        self.from.len() == loaded.len()
            && self.from.iter().zip(loaded).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

/// One source's addresses, its copy on disk, and what's loaded from it.
struct Feed {
    source: Source,
    urls: Vec<String>,
    cache: PathBuf,
    loaded: RwLock<Option<Arc<Loaded>>>,
    /// One download at a time.
    refreshing: Mutex<()>,
}

/// A brand index and the sources it was made of, not kept loaded by it.
type Brands = (Vec<Weak<Loaded>>, Arc<BrandIndex>);

pub struct Catalog {
    client: reqwest::Client,
    /// In order of preference: the first wins when a color is in two.
    feeds: Vec<Arc<Feed>>,
    view: RwLock<Option<Arc<View>>>,
    /// See [`Catalog::brands`].
    brands: RwLock<Option<Brands>>,
    /// Held while the brand index is made, so it's made once.
    building_brands: Mutex<()>,
    /// See [`CatalogConfig::share_url`].
    share_url: Option<String>,
}

impl Catalog {
    pub fn new(config: CatalogConfig) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .build()?;
        let feeds = [
            (Source::Ofd, config.urls, config.cache),
            (
                Source::SpoolmanDb,
                config.spoolmandb_urls,
                config.spoolmandb_cache,
            ),
            (
                Source::Rollcall,
                config.rollcalldb_urls,
                config.rollcalldb_cache,
            ),
        ]
        .into_iter()
        .filter(|(_, urls, _)| !urls.is_empty())
        .map(|(source, urls, cache)| {
            Arc::new(Feed {
                source,
                urls,
                cache,
                loaded: RwLock::new(None),
                refreshing: Mutex::new(()),
            })
        })
        .collect();
        Ok(Self {
            client,
            feeds,
            view: RwLock::new(None),
            brands: RwLock::new(None),
            building_brands: Mutex::new(()),
            share_url: config.share_url,
        })
    }

    pub fn enabled(&self) -> bool {
        !self.feeds.is_empty()
    }

    /// Starts loading the sources that aren't loaded yet, without waiting:
    /// when Rollcall starts, so the first scan finds a box in the catalog,
    /// and on a scan, should a source have failed to load.
    pub fn load(&self) {
        for feed in self.feeds.iter().filter(|f| f.current().is_none()) {
            let (feed, client) = (feed.clone(), self.client.clone());
            tokio::spawn(async move {
                if let Err(e) = feed.clone().get(client).await {
                    tracing::warn!("filament catalog ({}): {e:#}", feed.source.label());
                }
            });
        }
    }

    /// The brand names to look for in a label's text: every loaded
    /// source's, in order of preference, and the fixed list. Made once for
    /// the sources loaded (on a thread of its own: it reads every entry)
    /// and kept until one is loaded again; before any is, the fixed list
    /// alone. Never waits for a download.
    pub async fn brands(&self) -> Arc<BrandIndex> {
        if let Some(index) = self.current_brands() {
            return index;
        }
        // One build at a time: reads that missed wait for it, then find it.
        let _one = self.building_brands.lock().await;
        if let Some(index) = self.current_brands() {
            return index;
        }
        let loaded: Vec<Arc<Loaded>> = self.feeds.iter().filter_map(|f| f.current()).collect();
        if loaded.is_empty() {
            return BrandIndex::fixed();
        }
        let from: Vec<Weak<Loaded>> = loaded.iter().map(Arc::downgrade).collect();
        let built = tokio::task::spawn_blocking(move || {
            // Each name once, in order, before it's keyed and checked.
            let mut seen = HashSet::new();
            let names: Vec<&str> = loaded
                .iter()
                .flat_map(|c| c.entries.iter().map(|e| e.brand_name.as_str()))
                .filter(|n| seen.insert(*n))
                .collect();
            Arc::new(BrandIndex::new(names))
        })
        .await;
        match built {
            Ok(index) => {
                *self.brands.write().expect("catalog lock") = Some((from, index.clone()));
                index
            }
            Err(e) => {
                tracing::warn!("filament catalog: reading its brands stopped: {e}");
                BrandIndex::fixed()
            }
        }
    }

    /// The brand index for the sources loaded now: the fixed list if none
    /// is, the one made of them if it's been made, else `None`.
    fn current_brands(&self) -> Option<Arc<BrandIndex>> {
        let loaded: Vec<Arc<Loaded>> = self.feeds.iter().filter_map(|f| f.current()).collect();
        if loaded.is_empty() {
            return Some(BrandIndex::fixed());
        }
        let brands = self.brands.read().expect("catalog lock");
        let (from, index) = brands.as_ref()?;
        let same = from.len() == loaded.len()
            && from
                .iter()
                .zip(&loaded)
                .all(|(a, b)| std::ptr::eq(a.as_ptr(), Arc::as_ptr(b)));
        same.then(|| index.clone())
    }

    /// The repository whose issue forms take new filaments and
    /// corrections, unless sharing is turned off.
    pub fn share_url(&self) -> Option<&str> {
        self.share_url.as_deref()
    }

    /// The catalog's filaments whose box carries this barcode (as Rollcall
    /// keeps a scanned code), each with the size. Only what's already
    /// loaded is looked in, so a scan never waits for a download: a source
    /// not loaded yet starts loading in the background.
    pub async fn by_barcode(&self, code: &str) -> Vec<(Entry, Size)> {
        self.load();
        let loaded: Vec<Arc<Loaded>> = self.feeds.iter().filter_map(|f| f.current()).collect();
        if loaded.is_empty() {
            return Vec::new();
        }
        match self.view(loaded).await {
            Ok(view) => view.by_barcode(code),
            Err(e) => {
                tracing::warn!("filament catalog: {e:#}");
                Vec::new()
            }
        }
    }

    /// Up to `limit` colors matching every word of `query`, best first.
    /// Fails only when no source can be loaded.
    pub async fn search(&self, query: &str, limit: usize) -> Result<SearchResult> {
        let loaded = futures_util::future::join_all(
            self.feeds
                .iter()
                .map(|f| f.clone().get(self.client.clone())),
        )
        .await;
        let mut errors = Vec::new();
        let mut catalogs = Vec::new();
        for (feed, r) in self.feeds.iter().zip(loaded) {
            match r {
                Ok(c) => catalogs.push(c),
                Err(e) => {
                    tracing::warn!("filament catalog ({}): {e:#}", feed.source.label());
                    errors.push(format!("{}: {e:#}", feed.source.label()));
                }
            }
        }
        if catalogs.is_empty() {
            bail!("{}", errors.join("; "));
        }

        let view = self.view(catalogs).await?;

        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        // Each hit with its score, every source's record in it, and its
        // product line (the first of its records that has one).
        let mut hits: Vec<(i32, Entry, Vec<&Entry>, &str)> = Vec::new();
        // The hits by each key of the record that started them. A record
        // joins the first that shares a key and isn't another product line.
        let mut seen: HashMap<&str, Vec<usize>> = HashMap::new();
        if !words.is_empty() {
            for entries in &view.entries {
                for e in entries
                    .iter()
                    .filter(|e| words.iter().all(|w| e.haystack.contains(w.as_str())))
                {
                    let score = score(e, &words);
                    let joins = e
                        .keys
                        .iter()
                        .filter_map(|k| seen.get(k.as_str()))
                        .flatten()
                        .copied()
                        .find(|&i| same_line(hits[i].3, &e.line));
                    match joins {
                        Some(i) => {
                            let hit = &mut hits[i];
                            hit.0 = hit.0.max(score);
                            fill_in(&mut hit.1, e);
                            hit.2.push(e);
                            if hit.3.is_empty() {
                                hit.3 = &e.line;
                            }
                        }
                        None => {
                            for k in &e.keys {
                                seen.entry(k.as_str()).or_default().push(hits.len());
                            }
                            hits.push((score, e.clone(), vec![e], &e.line));
                        }
                    }
                }
            }
        }
        // The same color's record in another source, one the words didn't
        // match, is found by its keys.
        for (score, e, records, line) in &mut hits {
            let was = e.discontinued;
            view.correct(e, records, line);
            if e.discontinued != was {
                *score += if e.discontinued { -100 } else { 100 };
            }
        }
        hits.sort_by(|a, b| {
            b.0.cmp(&a.0)
                // The Open Filament Database first when they're as good.
                .then_with(|| a.1.source.cmp(&b.1.source))
                .then_with(|| a.1.brand_name.cmp(&b.1.brand_name))
                .then_with(|| a.1.product_name.cmp(&b.1.product_name))
                .then_with(|| a.1.color_name.cmp(&b.1.color_name))
        });
        let sources: Vec<Status> = view.from.iter().map(|c| c.status.clone()).collect();
        Ok(SearchResult {
            results: hits.into_iter().take(limit).map(|(_, e, ..)| e).collect(),
            status: sources[0].clone(),
            sources,
        })
    }

    /// The loaded sources with renames applied: the last ones made, if
    /// they're of these, else made again (on a thread of its own, as a
    /// source may have to be copied).
    async fn view(&self, catalogs: Vec<Arc<Loaded>>) -> Result<Arc<View>> {
        if let Some(v) = self
            .view
            .read()
            .expect("catalog lock")
            .as_ref()
            .filter(|v| v.is_of(&catalogs))
        {
            return Ok(v.clone());
        }
        let view = tokio::task::spawn_blocking(move || Arc::new(View::new(catalogs)))
            .await
            .context("correcting the catalog")?;
        *self.view.write().expect("catalog lock") = Some(view.clone());
        Ok(view)
    }
}

impl Feed {
    fn current(&self) -> Option<Arc<Loaded>> {
        self.loaded.read().expect("catalog lock").clone()
    }

    /// The catalog, loading it first if there's none yet. A stale copy is
    /// returned at once and refreshed in the background.
    async fn get(self: Arc<Self>, client: reqwest::Client) -> Result<Arc<Loaded>> {
        if let Some(c) = self.current() {
            if age(c.fetched) > MAX_AGE {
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
    async fn parse(&self, bytes: Vec<u8>) -> Result<(Parsed, Vec<u8>)> {
        let source = self.source;
        tokio::task::spawn_blocking(move || {
            let none = |(e, s)| (e, s, Corrections::default());
            let read = match source {
                Source::Ofd => parse(&bytes).map(none),
                Source::SpoolmanDb => parse_spoolmandb(&bytes).map(none),
                Source::Rollcall => parse_rollcalldb(&bytes),
            };
            read.map(|c| (c, bytes))
        })
        .await
        .context("reading the catalog")?
    }

    /// Loads the cached copy if it's fresh (or `use_stale_cache` and there's
    /// nothing else), else downloads a new one.
    async fn refresh(&self, client: &reqwest::Client, use_stale_cache: bool) -> Result<()> {
        let _one = self.refreshing.lock().await;
        // Someone else may have just finished.
        if self.current().is_some_and(|c| age(c.fetched) <= MAX_AGE) {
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
                    tracing::info!(
                        "loaded the filament catalog from {url}: {} colors",
                        c.0.len()
                    );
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

    fn set(&self, (entries, mut status, corrections): Parsed, fetched: SystemTime) -> Result<()> {
        status.entries = entries.len();
        status.fetched_at = Some(DateTime::<Utc>::from(fetched));
        *self.loaded.write().expect("catalog lock") = Some(Arc::new(Loaded {
            entries: Arc::new(entries),
            corrections,
            status,
            fetched,
        }));
        Ok(())
    }
}

/// The bytes at `url`, or in the local file it names.
async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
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

/// Fills what `e` lacks from the same color in a later source: missing
/// values, and sizes it doesn't list (marked as `other`'s).
fn fill_in(e: &mut Entry, other: &Entry) {
    macro_rules! gap {
        ($($f:ident),*) => {$(
            if e.$f.is_none() {
                e.$f = other.$f.clone();
            }
        )*};
    }
    // The source that knows more colors has them all.
    if other.color_hexes.len() > e.color_hexes.len() {
        e.color_hexes = other.color_hexes.clone();
        e.color_hex = e.color_hexes.first().cloned();
    }
    if e.color_hexes.len() < 2 {
        e.multi_color = None;
    } else if e.multi_color.is_none() {
        e.multi_color = other.multi_color;
    }
    gap!(
        color_hex,
        finish,
        nozzle_temp_min_c,
        nozzle_temp_max_c,
        bed_temp_min_c,
        bed_temp_max_c,
        print_speed_min_mm_s,
        print_speed_max_mm_s,
        drying_temp_c,
        drying_time_min,
        density_g_cm3,
        td_value
    );
    for s in &other.sizes {
        match e
            .sizes
            .iter_mut()
            .find(|t| t.weight_g == s.weight_g && t.diameter_mm == s.diameter_mm)
        {
            Some(t) => {
                if t.tare_g.is_none() {
                    t.tare_g = s.tare_g;
                }
                for code in &s.barcodes {
                    if !t.barcodes.contains(code) {
                        t.barcodes.push(code.clone());
                    }
                }
            }
            None => e.sizes.push(Size {
                from_id: s.from_id.clone().or_else(|| Some(other.id.clone())),
                ..s.clone()
            }),
        }
    }
    sort_sizes(&mut e.sizes);
}

/// The words of a name with "Plus" as "+" and a "+" joined to the word
/// before it: "PLA Plus" and "PLA +" are both "PLA+".
fn plus_words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| {
            if w.eq_ignore_ascii_case("plus") {
                "+"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" +", "+")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Only the letters, digits and "+", lowercase: PLA and PLA+ are two
/// materials.
fn squash(s: &str) -> String {
    plus_words(s)
        .join(" ")
        .chars()
        .filter(|c| *c == '+' || c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The material as keys see it: a product named "Standard PLA+" or "PLA
/// Plus" is a PLA+ even when its material is PLA, as the Open Filament
/// Database often has it. For SpoolmanDB the product is the material as
/// written, so its "ABS+" (code ABS) stays an ABS+.
fn key_material(material: &str, product: &str) -> String {
    let m = squash(material);
    if m.is_empty() || m.ends_with('+') {
        return material.to_string();
    }
    let plus = format!("{m}+");
    if plus_words(product).iter().any(|w| squash(w) == plus) {
        format!("{material}+")
    } else {
        material.to_string()
    }
}

/// A SpoolmanDB color's keys. Its product is the material as written, so
/// its "ABS+" (code ABS) stays an ABS+. A "Plus" in front of the color may
/// belong to the material, so such a color has a second key with it there:
/// AzureFilm's ABS "Plus BLACK" is the Black of its ABS Plus, an ABS+, while
/// TECBEARS' PLA "Plus High Speed Grey" is the Open Filament Database's
/// "Plus High Speed PLA" in Grey.
fn spoolmandb_keys(brand: &str, material: &str, written: &str, name: &str) -> Vec<String> {
    let key = key_material(material, written);
    let mut keys = vec![match_key(brand, &key, name)];
    let words = plus_words(name);
    if let Some((first, rest)) = words.split_first()
        && first == "+"
        && !rest.is_empty()
    {
        let key = if squash(&key).ends_with('+') {
            key
        } else {
            format!("{key}+")
        };
        keys.push(match_key(brand, &key, &rest.join(" ")));
    }
    keys
}

/// Brand, material and color with only letters and digits, lowercase: the
/// same color in two sources has the same key.
fn match_key(brand: &str, material: &str, color: &str) -> String {
    [brand, material, color].map(squash).join("|")
}

/// A product line as names compare: without the brand's words and the
/// material word, squashed like a key ("Sunlu PLA Matte" and "PLA Matte"
/// are both "matte"). Only the material, or no product name, is no line.
/// The same rule as the frontend's `findMatch` and the Rollcall Filament
/// Database's duplicate check.
fn product_line(product: &str, brand: &str, material: &str) -> String {
    let key = key_material(material, product);
    let drop: Vec<String> = brand
        .split_whitespace()
        .chain([material, key.as_str()])
        .map(squash)
        .collect();
    plus_words(product)
        .iter()
        .map(|w| squash(w))
        .filter(|w| !w.is_empty() && !drop.contains(w))
        .collect()
}

/// Two product lines are of one filament when they're the same or either
/// is none: "PLA Matte" and "PLA Silk" in Black are two filaments.
fn same_line(a: &str, b: &str) -> bool {
    a.is_empty() || b.is_empty() || a == b
}

/// An Open Filament Database color's keys: by its name, and by its product
/// line and name without the material ("PolyLite PETG", "Blue" is also
/// "PolyLite Blue").
fn ofd_keys(brand: &str, material: &str, product: &str, color: &str) -> Vec<String> {
    let key = key_material(material, product);
    let mut keys = vec![match_key(brand, &key, color)];
    let line: Vec<String> = plus_words(product)
        .into_iter()
        .filter(|w| !w.eq_ignore_ascii_case(material) && !w.eq_ignore_ascii_case(&key))
        .collect();
    if !line.is_empty() {
        keys.push(match_key(
            brand,
            &key,
            &format!("{} {color}", line.join(" ")),
        ));
    }
    keys
}

/// Sizes still sold first, then 1.75 mm before thicker, and the usual 1 kg
/// before others; the same size listed twice keeps its spool weight.
fn sort_sizes(sizes: &mut Vec<Size>) {
    sizes.sort_by(|a, b| {
        a.discontinued
            .cmp(&b.discontinued)
            .then(a.diameter_mm.total_cmp(&b.diameter_mm))
            .then(
                (a.weight_g - 1000.0)
                    .abs()
                    .total_cmp(&(b.weight_g - 1000.0).abs()),
            )
            .then(b.weight_g.total_cmp(&a.weight_g))
            .then(a.tare_g.is_none().cmp(&b.tare_g.is_none()))
    });
    sizes.dedup_by(|b, a| a.weight_g == b.weight_g && a.diameter_mm == b.diameter_mm);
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

/// Whole words that match rank first, and colors still made before discontinued ones.
fn score(e: &Entry, words: &[String]) -> i32 {
    let mut s = 0;
    for w in words {
        for field in [
            &e.color_name,
            &e.brand_name,
            &e.material_code,
            &e.product_name,
        ] {
            let f = field.to_lowercase();
            if f == *w {
                s += 3;
            } else if f.split(|c: char| !c.is_alphanumeric()).any(|p| p == w) {
                s += 2;
            }
        }
    }
    if e.discontinued {
        s -= 100;
    }
    s
}

// The parts of all.json Rollcall reads; everything else is ignored.

#[derive(Deserialize)]
struct All {
    version: Option<String>,
    generated_at: Option<String>,
    #[serde(default)]
    brands: Vec<Brand>,
    #[serde(default)]
    materials: Vec<Material>,
    #[serde(default)]
    filaments: Vec<Filament>,
    #[serde(default)]
    variants: Vec<Variant>,
    #[serde(default)]
    sizes: Vec<SizeRow>,
}

#[derive(Deserialize)]
struct Brand {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Material {
    id: String,
    material: String,
}

#[derive(Deserialize)]
struct Filament {
    id: String,
    brand_id: String,
    material_id: String,
    name: String,
    min_print_temperature: Option<f64>,
    max_print_temperature: Option<f64>,
    min_bed_temperature: Option<f64>,
    max_bed_temperature: Option<f64>,
    min_print_speed: Option<f64>,
    max_print_speed: Option<f64>,
    dry_temperature: Option<f64>,
    /// Hours.
    dry_time: Option<f64>,
    density: Option<f64>,
    #[serde(default)]
    discontinued: bool,
}

#[derive(Deserialize)]
struct Variant {
    id: String,
    filament_id: String,
    name: String,
    /// One color, or a list for a filament of several.
    color_hex: Option<serde_json::Value>,
    /// What the color is like, as flags: `"translucent": true` and so on.
    traits: Option<serde_json::Value>,
    #[serde(default)]
    discontinued: bool,
}

/// An Open Filament Database color's hex codes: the one it has, or each of
/// its list. Anything else there is no color.
fn ofd_hexes(v: Option<&serde_json::Value>) -> Vec<String> {
    match v {
        Some(serde_json::Value::String(one)) => ofd_hex(one).into_iter().collect(),
        Some(serde_json::Value::Array(many)) => many
            .iter()
            .filter_map(|h| h.as_str().and_then(ofd_hex))
            .collect(),
        _ => Vec::new(),
    }
}

/// The finish an Open Filament Database color's traits name, most telling
/// first, and whether its colors are side by side or change along it.
fn ofd_traits(traits: Option<&serde_json::Value>) -> (Option<Finish>, Option<MultiColor>) {
    let Some(traits) = traits.and_then(serde_json::Value::as_object) else {
        return (None, None);
    };
    let has = |name: &str| traits.get(name).and_then(serde_json::Value::as_bool) == Some(true);
    let finish = [
        (Finish::Glow, &["glow"][..]),
        (Finish::Sparkle, &["glitter", "sparkle"]),
        (Finish::Marble, &["imitates_marble"]),
        (Finish::Wood, &["imitates_wood", "contains_wood"]),
        (Finish::Silk, &["silk"]),
        (Finish::Matte, &["matte"]),
        (Finish::Translucent, &["translucent", "transparent"]),
        (Finish::Carbon, &["contains_carbon_fiber"]),
    ]
    .into_iter()
    .find(|(_, names)| names.iter().any(|n| has(n)))
    .map(|(f, _)| f);
    let multi = if has("gradual_color_change") {
        Some(MultiColor::Gradient)
    } else if has("coextruded") {
        Some(MultiColor::Coextruded)
    } else {
        None
    };
    (finish, multi)
}

/// "#3d3e3d" as "#3D3E3D"; anything else isn't a color.
fn ofd_hex(h: &str) -> Option<String> {
    (h.len() == 7 && h.starts_with('#') && h[1..].chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| h.to_uppercase())
}

/// An entry's colors and how they're carried: the kind the source gave or
/// the names suggest, and none at all for fewer than two colors.
fn colors_of(
    mut hexes: Vec<String>,
    multi: Option<MultiColor>,
    names: &[Option<&str>],
) -> (Option<String>, Vec<String>, Option<MultiColor>) {
    hexes.truncate(MAX_COLORS);
    let multi = (hexes.len() > 1)
        .then(|| multi.or_else(|| MultiColor::guess(names)))
        .flatten();
    (hexes.first().cloned(), hexes, multi)
}

#[derive(Deserialize)]
struct SizeRow {
    variant_id: String,
    filament_weight: Option<f64>,
    diameter: Option<f64>,
    empty_spool_weight: Option<f64>,
    #[serde(default)]
    discontinued: bool,
    // The box's barcode, under any of the names the database has used.
    gtin: Option<serde_json::Value>,
    ean: Option<serde_json::Value>,
    upc: Option<serde_json::Value>,
    barcode: Option<serde_json::Value>,
}

/// The barcodes in some fields of a record: a code as text or a number, or
/// a list of them, each as Rollcall keeps a scanned code. One that isn't a
/// code is left out, and each is listed once.
fn codes_in(fields: &[Option<serde_json::Value>]) -> Vec<String> {
    fn add(v: &serde_json::Value, out: &mut Vec<String>) {
        let code = match v {
            serde_json::Value::String(t) => gtin(t, false),
            serde_json::Value::Number(n) => n.as_u64().and_then(|n| gtin(&n.to_string(), true)),
            serde_json::Value::Array(list) => {
                for v in list {
                    add(v, out);
                }
                return;
            }
            _ => return,
        };
        if let Some(code) = code
            && let Ok(code) = crate::repo::barcodes::normalize(&code)
            && !out.contains(&code)
        {
            out.push(code);
        }
    }
    let mut out = Vec::new();
    for v in fields.iter().flatten() {
        add(v, &mut out);
    }
    out
}

/// A box barcode as a scanner reads it, from how a catalog wrote it: the
/// digits of an EAN-8, UPC-A, EAN-13 or GTIN-14 with a right check digit,
/// without dashes or spaces, a GTIN-14 that's an EAN-13 with a 0 in front
/// as that EAN-13. Written as a number, a code lost its leading 0s: a
/// 7-digit one is an EAN-8's, 9 to 11 digits a UPC-A's. Anything else,
/// such as "TBD", isn't a code.
fn gtin(text: &str, from_number: bool) -> Option<String> {
    let mut d: String = text
        .trim()
        .chars()
        .filter(|c| *c != ' ' && *c != '-')
        .collect();
    if d.is_empty() || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if from_number {
        let to = match d.len() {
            7 => 8,
            9..=11 => 12,
            n => n,
        };
        d = format!("{d:0>to$}");
    }
    if ![8, 12, 13, 14].contains(&d.len()) {
        return None;
    }
    // The check digit: the others weighted 3, 1, 3… from the right.
    let digits: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    let (body, check) = digits.split_at(digits.len() - 1);
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| if i % 2 == 0 { v * 3 } else { *v })
        .sum();
    if (10 - sum % 10) % 10 != check[0] {
        return None;
    }
    if d.len() == 14 && d.starts_with('0') {
        d.remove(0);
    }
    Some(d)
}

/// Takes a code more than one record carries out of their sizes' own
/// codes, into `shared_barcodes`.
fn share_codes<'a>(sizes: impl Iterator<Item = (&'a str, &'a mut Vec<Size>)>) {
    let mut sizes: Vec<(&str, &mut Vec<Size>)> = sizes.collect();
    let mut owners: HashMap<String, Vec<&str>> = HashMap::new();
    for (id, list) in &sizes {
        for code in list.iter().flat_map(|s| &s.barcodes) {
            let o = owners.entry(code.clone()).or_default();
            if !o.contains(id) {
                o.push(id);
            }
        }
    }
    for (_, list) in &mut sizes {
        for size in list.iter_mut() {
            let (shared, own) = std::mem::take(&mut size.barcodes)
                .into_iter()
                .partition(|c| owners.get(c).is_some_and(|o| o.len() > 1));
            size.barcodes = own;
            size.shared_barcodes = shared;
        }
    }
}

/// Unpacks `bytes` if they're gzipped, and reads the JSON.
fn read_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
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

/// Reads the Open Filament Database's `all.json` into one entry per color.
fn parse(bytes: &[u8]) -> Result<(Vec<Entry>, Status)> {
    let json: All = read_json(bytes)?;

    let brands: HashMap<&str, &str> = json
        .brands
        .iter()
        .map(|b| (b.id.as_str(), b.name.as_str()))
        .collect();
    let materials: HashMap<&str, &str> = json
        .materials
        .iter()
        .map(|m| (m.id.as_str(), m.material.as_str()))
        .collect();
    let filaments: HashMap<&str, &Filament> =
        json.filaments.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut sizes: HashMap<&str, Vec<Size>> = HashMap::new();
    for s in &json.sizes {
        let (Some(weight_g), Some(diameter_mm)) = (s.filament_weight, s.diameter) else {
            continue;
        };
        sizes.entry(s.variant_id.as_str()).or_default().push(Size {
            weight_g,
            diameter_mm,
            tare_g: s.empty_spool_weight.filter(|w| *w > 0.0),
            discontinued: s.discontinued,
            from_id: None,
            barcodes: codes_in(&[
                s.gtin.clone(),
                s.ean.clone(),
                s.upc.clone(),
                s.barcode.clone(),
            ]),
            shared_barcodes: Vec::new(),
        });
    }
    share_codes(sizes.iter_mut().map(|(id, list)| (*id, list)));

    let deg = |v: Option<f64>| {
        v.filter(|v| *v > 0.0 && *v < 1000.0)
            .map(|v| v.round() as i32)
    };
    let mut entries = Vec::with_capacity(json.variants.len());
    for v in &json.variants {
        let Some(f) = filaments.get(v.filament_id.as_str()) else {
            continue;
        };
        let (Some(brand), Some(material)) = (
            brands.get(f.brand_id.as_str()),
            materials.get(f.material_id.as_str()),
        ) else {
            continue;
        };
        let product = product_name(brand, &f.name);
        let mut sizes = sizes.remove(v.id.as_str()).unwrap_or_default();
        sort_sizes(&mut sizes);
        let haystack = format!("{brand} {material} {product} {}", v.name).to_lowercase();
        let material_code =
            materials::from_text(material).unwrap_or_else(|| material.to_uppercase());
        let names = [Some(product.as_str()), Some(v.name.as_str())];
        let (trait_finish, trait_multi) = ofd_traits(v.traits.as_ref());
        let hexes = ofd_hexes(v.color_hex.as_ref());
        let (color_hex, color_hexes, multi_color) = colors_of(hexes, trait_multi, &names);
        entries.push(Entry {
            id: v.id.clone(),
            source: Source::Ofd,
            keys: ofd_keys(brand, material, &product, &v.name),
            key_material: material.to_string(),
            line: product_line(&product, brand, &material_code),
            brand_name: brand.to_string(),
            finish: trait_finish.or_else(|| Finish::guess(&material_code, &names)),
            material_code,
            product_name: product,
            color_name: v.name.clone(),
            color_hex,
            color_hexes,
            multi_color,
            nozzle_temp_min_c: deg(f.min_print_temperature),
            nozzle_temp_max_c: deg(f.max_print_temperature),
            // A bed at 0 °C means no heated bed is needed; keep it.
            bed_temp_min_c: f
                .min_bed_temperature
                .filter(|v| (0.0..200.0).contains(v))
                .map(|v| v.round() as i32),
            bed_temp_max_c: f
                .max_bed_temperature
                .filter(|v| (0.0..200.0).contains(v))
                .map(|v| v.round() as i32),
            print_speed_min_mm_s: deg(f.min_print_speed),
            print_speed_max_mm_s: deg(f.max_print_speed),
            drying_temp_c: deg(f.dry_temperature),
            drying_time_min: f
                .dry_time
                .filter(|h| *h > 0.0 && *h < 100.0)
                .map(|h| (h * 60.0).round() as i32),
            density_g_cm3: f.density.filter(|d| *d > 0.0 && *d < 10.0),
            td_value: None,
            discontinued: v.discontinued || f.discontinued,
            sizes,
            haystack,
        });
    }
    if entries.is_empty() {
        bail!("the catalog has no filaments");
    }
    let status = Status {
        source: Source::Ofd,
        name: Source::Ofd.label(),
        version: json.version,
        generated_at: json.generated_at,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status))
}

// SpoolmanDB's compiled filaments.json: one row per color, weight and
// diameter. Only the fields Rollcall reads.

#[derive(Deserialize)]
struct SpoolmanRow {
    id: String,
    manufacturer: String,
    /// The color's name, sometimes with a finish ("Matte Ivory White").
    name: String,
    material: String,
    density: Option<f64>,
    weight: Option<f64>,
    spool_weight: Option<f64>,
    diameter: Option<f64>,
    color_hex: Option<String>,
    color_hexes: Option<Vec<String>>,
    /// "matte" or "glossy".
    finish: Option<String>,
    /// "coaxial" (side by side in the strand) or "longitudinal" (along it).
    multi_color_direction: Option<String>,
    /// "marble" or "sparkle".
    pattern: Option<String>,
    translucent: Option<bool>,
    glow: Option<bool>,
    transmission_distance: Option<f64>,
    extruder_temp: Option<f64>,
    extruder_temp_range: Option<Vec<f64>>,
    bed_temp: Option<f64>,
    bed_temp_range: Option<Vec<f64>>,
}

/// Reads SpoolmanDB's `filaments.json` into one entry per color, with its
/// weights and diameters as sizes.
fn parse_spoolmandb(bytes: &[u8]) -> Result<(Vec<Entry>, Status)> {
    let rows: Vec<SpoolmanRow> = read_json(bytes)?;
    let deg = |v: f64| (v > 0.0 && v < 1000.0).then(|| v.round() as i32);
    // A single value, or a range of two.
    let temps = |one: Option<f64>, range: &Option<Vec<f64>>| match range.as_deref() {
        Some([lo, hi]) => (deg(*lo), deg(*hi)),
        _ => {
            let t = one.and_then(deg);
            (t, t)
        }
    };
    let mut entries: Vec<Entry> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in &rows {
        let (brand, name) = (r.manufacturer.trim(), r.name.trim());
        if brand.is_empty() || name.is_empty() || r.material.trim().is_empty() {
            continue;
        }
        let material = material_code(&r.material);
        let size = match (r.weight, r.diameter) {
            (Some(w), Some(d)) if w > 0.0 && d > 0.0 => Some(Size {
                weight_g: w,
                diameter_mm: d,
                tare_g: r.spool_weight.filter(|w| *w > 0.0),
                discontinued: false,
                from_id: None,
                barcodes: Vec::new(),
                shared_barcodes: Vec::new(),
            }),
            _ => None,
        };
        // The row id ends with the weight, diameter and spool type.
        let color_id = r.id.rsplitn(4, '_').last().unwrap_or(&r.id);
        let keys = spoolmandb_keys(brand, &material, r.material.trim(), name);
        if let Some(&i) = index.get(&keys[0]) {
            if let Some(size) = size {
                entries[i].sizes.push(size);
            }
            continue;
        }
        let (nozzle_min, nozzle_max) = temps(r.extruder_temp, &r.extruder_temp_range);
        let (bed_min, bed_max) = temps(r.bed_temp, &r.bed_temp_range);
        // One color, or the list for a filament of several.
        let hexes: Vec<String> = match r.color_hexes.as_deref() {
            Some(list) if !list.is_empty() => list.iter().filter_map(|h| spoolman_hex(h)).collect(),
            _ => r
                .color_hex
                .as_deref()
                .and_then(spoolman_hex)
                .into_iter()
                .collect(),
        };
        let names = [Some(r.material.trim()), Some(name)];
        let direction = match r.multi_color_direction.as_deref() {
            Some("coaxial") => Some(MultiColor::Coextruded),
            Some("longitudinal") => Some(MultiColor::Gradient),
            _ => None,
        };
        let (color_hex, color_hexes, multi_color) = colors_of(hexes, direction, &names);
        index.insert(keys[0].clone(), entries.len());
        entries.push(Entry {
            id: format!("spoolmandb:{color_id}"),
            source: Source::SpoolmanDb,
            haystack: format!("{brand} {} {} {name}", r.material, material).to_lowercase(),
            keys,
            key_material: material.clone(),
            line: String::new(),
            brand_name: brand.to_string(),
            product_name: r.material.trim().to_string(),
            finish: spoolman_finish(r).or_else(|| Finish::guess(&material, &names)),
            material_code: material,
            color_name: name.to_string(),
            color_hex,
            color_hexes,
            multi_color,
            nozzle_temp_min_c: nozzle_min,
            nozzle_temp_max_c: nozzle_max,
            bed_temp_min_c: bed_min,
            bed_temp_max_c: bed_max,
            print_speed_min_mm_s: None,
            print_speed_max_mm_s: None,
            drying_temp_c: None,
            drying_time_min: None,
            density_g_cm3: r.density.filter(|d| *d > 0.0 && *d < 10.0),
            td_value: r.transmission_distance.filter(|t| *t > 0.0 && *t < 100.0),
            discontinued: false,
            sizes: size.into_iter().collect(),
        });
    }
    for e in &mut entries {
        sort_sizes(&mut e.sizes);
    }
    if entries.is_empty() {
        bail!("the catalog has no filaments");
    }
    let status = Status {
        source: Source::SpoolmanDb,
        name: Source::SpoolmanDb.label(),
        version: None,
        generated_at: None,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status))
}

// The Rollcall Filament Database's filaments.json: additions in Rollcall's
// catalog fields, and corrections to the other sources' records.

#[derive(Deserialize)]
struct RollcallDb {
    version: Option<String>,
    generated_at: Option<String>,
    #[serde(default)]
    additions: Vec<serde_json::Value>,
    #[serde(default)]
    corrections: Vec<serde_json::Value>,
}

/// A range as `[min, max]`.
type Range = [Option<f64>; 2];

#[derive(Deserialize)]
struct Addition {
    id: String,
    brand: String,
    material: String,
    #[serde(default)]
    product: String,
    color: String,
    color_hex: Option<String>,
    #[serde(default)]
    color_hexes: Vec<String>,
    multi_color: Option<MultiColor>,
    finish: Option<Finish>,
    translucent: Option<bool>,
    glow: Option<bool>,
    density_g_cm3: Option<f64>,
    td_value: Option<f64>,
    nozzle_temp_c: Option<Range>,
    bed_temp_c: Option<Range>,
    print_speed_mm_s: Option<Range>,
    drying: Option<Drying>,
    #[serde(default)]
    discontinued: bool,
    #[serde(default)]
    sizes: Vec<AdditionSize>,
}

#[derive(Deserialize)]
struct Drying {
    temp_c: Option<f64>,
    time_min: Option<f64>,
}

#[derive(Deserialize)]
struct AdditionSize {
    weight_g: f64,
    diameter_mm: f64,
    empty_spool_g: Option<f64>,
    #[serde(default)]
    discontinued: bool,
    #[serde(default)]
    barcodes: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct CorrectionRow {
    upstream_id: String,
    fields: serde_json::Map<String, serde_json::Value>,
}

/// One change a correction makes, in Rollcall's catalog fields.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Brand(String),
    Material(String),
    Product(String),
    Color(String),
    ColorHex(String),
    ColorHexes(Vec<String>),
    MultiColor(MultiColor),
    Finish(Finish),
    NozzleTemp(Option<i32>, Option<i32>),
    BedTemp(Option<i32>, Option<i32>),
    PrintSpeed(Option<i32>, Option<i32>),
    DryingTemp(i32),
    DryingTime(i32),
    Density(f64),
    Td(f64),
    Discontinued(bool),
    /// To the size of this weight and diameter, if the record has it.
    Size {
        weight_g: f64,
        diameter_mm: f64,
        change: SizeChange,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum SizeChange {
    Weight(f64),
    Tare(f64),
    Discontinued(bool),
}

impl Change {
    /// A new brand, material, product line or color name: changes how
    /// records line up across the sources.
    fn is_identity(&self) -> bool {
        matches!(
            self,
            Change::Brand(_) | Change::Material(_) | Change::Product(_) | Change::Color(_)
        )
    }
}

/// The changes a correction makes to one record.
pub type Fields = Vec<Change>;

/// The Rollcall Filament Database's corrections, by the id of the record
/// they fix (as [`Entry::id`] has it).
#[derive(Debug, Default)]
pub struct Corrections {
    /// Renames, applied before records are matched.
    pub identity: HashMap<String, Fields>,
    /// Everything else, applied to a search's results.
    pub specs: HashMap<String, Fields>,
}

/// A number of degrees, mm/s or minutes, rounded.
fn whole(v: f64) -> Option<i32> {
    (v.is_finite() && v.abs() < 1e6).then(|| v.round() as i32)
}

fn range(r: Option<Range>) -> (Option<i32>, Option<i32>) {
    let [lo, hi] = r.unwrap_or_default();
    (lo.and_then(whole), hi.and_then(whole))
}

/// What a correction's `fields` key and value change, or None for a field
/// Rollcall's catalog doesn't hold (or a value it can't read).
fn changes(key: &str, value: &serde_json::Value) -> Option<Vec<Change>> {
    let text = || value.as_str().map(|s| s.trim().to_string());
    let number = || value.as_f64();
    let pair = || {
        serde_json::from_value::<Range>(value.clone())
            .ok()
            .map(Some)
            .map(range)
    };
    let one = |c: Option<Change>| c.map(|c| vec![c]);
    match key {
        "brand" => one(text().filter(|s| !s.is_empty()).map(Change::Brand)),
        "material" => one(text().filter(|s| !s.is_empty()).map(Change::Material)),
        "product" => one(text().map(Change::Product)),
        "color" => one(text().filter(|s| !s.is_empty()).map(Change::Color)),
        "color_hex" => one(value.as_str().and_then(ofd_hex).map(Change::ColorHex)),
        "color_hexes" => {
            let hexes: Vec<String> = value
                .as_array()?
                .iter()
                .filter_map(|h| h.as_str().and_then(ofd_hex))
                .collect();
            one((!hexes.is_empty()).then_some(Change::ColorHexes(hexes)))
        }
        "multi_color" => one(serde_json::from_value(value.clone())
            .ok()
            .map(Change::MultiColor)),
        "finish" => one(serde_json::from_value(value.clone())
            .ok()
            .map(Change::Finish)),
        "nozzle_temp_c" => one(pair().map(|(a, b)| Change::NozzleTemp(a, b))),
        "bed_temp_c" => one(pair().map(|(a, b)| Change::BedTemp(a, b))),
        "print_speed_mm_s" => one(pair().map(|(a, b)| Change::PrintSpeed(a, b))),
        "drying.temp_c" => one(number().and_then(whole).map(Change::DryingTemp)),
        "drying.time_min" => one(number().and_then(whole).map(Change::DryingTime)),
        "drying" => {
            let d: Drying = serde_json::from_value(value.clone()).ok()?;
            let list: Vec<Change> = [
                d.temp_c.and_then(whole).map(Change::DryingTemp),
                d.time_min.and_then(whole).map(Change::DryingTime),
            ]
            .into_iter()
            .flatten()
            .collect();
            (!list.is_empty()).then_some(list)
        }
        "density_g_cm3" => one(number().map(Change::Density)),
        "td_value" => one(number().map(Change::Td)),
        "discontinued" => one(value.as_bool().map(Change::Discontinued)),
        _ => {
            // sizes[1000,1.75].empty_spool_g
            let (size, field) = key.strip_prefix("sizes[")?.split_once("].")?;
            let (w, d) = size.split_once(',')?;
            let (weight_g, diameter_mm) = (w.trim().parse().ok()?, d.trim().parse().ok()?);
            let change = match field {
                "weight_g" => SizeChange::Weight(number().filter(|w| *w > 0.0)?),
                "empty_spool_g" => SizeChange::Tare(number().filter(|w| *w >= 0.0)?),
                "discontinued" => SizeChange::Discontinued(value.as_bool()?),
                _ => return None,
            };
            one(Some(Change::Size {
                weight_g,
                diameter_mm,
                change,
            }))
        }
    }
}

/// Applies a correction's changes to an entry.
fn apply(e: &mut Entry, changes: &[Change]) {
    let (mut renamed, mut resized) = (false, false);
    for c in changes {
        match c {
            Change::Brand(v) => e.brand_name = v.clone(),
            Change::Material(v) => {
                let code = materials::from_text(v).unwrap_or_else(|| v.to_uppercase());
                // SpoolmanDB's keys use the code, the others the name.
                e.key_material = match e.source {
                    Source::SpoolmanDb => code.clone(),
                    Source::Ofd | Source::Rollcall => v.clone(),
                };
                // SpoolmanDB's product is its material as written, which
                // its key reads a "+" from.
                if e.source == Source::SpoolmanDb {
                    e.product_name = v.clone();
                }
                e.material_code = code;
            }
            Change::Product(v) => e.product_name = v.clone(),
            Change::Color(v) => e.color_name = v.clone(),
            Change::ColorHex(h) => {
                if e.color_hexes.len() > 1 {
                    e.color_hexes[0] = h.clone();
                } else {
                    e.color_hexes = vec![h.clone()];
                }
                e.color_hex = Some(h.clone());
            }
            Change::ColorHexes(hexes) => {
                let names = [Some(e.product_name.as_str()), Some(e.color_name.as_str())];
                let (hex, hexes, multi) = colors_of(hexes.clone(), e.multi_color, &names);
                (e.color_hex, e.color_hexes, e.multi_color) = (hex, hexes, multi);
            }
            Change::MultiColor(m) => e.multi_color = Some(*m),
            Change::Finish(f) => e.finish = Some(*f),
            Change::NozzleTemp(a, b) => (e.nozzle_temp_min_c, e.nozzle_temp_max_c) = (*a, *b),
            Change::BedTemp(a, b) => (e.bed_temp_min_c, e.bed_temp_max_c) = (*a, *b),
            Change::PrintSpeed(a, b) => (e.print_speed_min_mm_s, e.print_speed_max_mm_s) = (*a, *b),
            Change::DryingTemp(t) => e.drying_temp_c = Some(*t),
            Change::DryingTime(t) => e.drying_time_min = Some(*t),
            Change::Density(d) => e.density_g_cm3 = Some(*d),
            Change::Td(t) => e.td_value = Some(*t),
            Change::Discontinued(d) => e.discontinued = *d,
            Change::Size {
                weight_g,
                diameter_mm,
                change,
            } => {
                let Some(s) = e
                    .sizes
                    .iter_mut()
                    .find(|s| s.weight_g == *weight_g && s.diameter_mm == *diameter_mm)
                else {
                    continue;
                };
                match change {
                    SizeChange::Weight(w) => s.weight_g = *w,
                    SizeChange::Tare(t) => s.tare_g = Some(*t),
                    SizeChange::Discontinued(d) => s.discontinued = *d,
                }
                resized = true;
            }
        }
        renamed |= c.is_identity();
    }
    if e.color_hexes.len() < 2 {
        e.multi_color = None;
    }
    if resized {
        sort_sizes(&mut e.sizes);
    }
    if renamed {
        e.index();
    }
}

/// An addition as a catalog entry, or None when it has no name.
fn addition_entry(a: Addition) -> Option<Entry> {
    let (brand, material, color) = (a.brand.trim(), a.material.trim(), a.color.trim());
    if brand.is_empty() || material.is_empty() || color.is_empty() {
        return None;
    }
    let product = a.product.trim();
    let material_code = materials::from_text(material).unwrap_or_else(|| material.to_uppercase());
    let names = [Some(product), Some(color)];
    let hexes: Vec<String> = if a.color_hexes.is_empty() {
        a.color_hex
            .as_deref()
            .and_then(ofd_hex)
            .into_iter()
            .collect()
    } else {
        a.color_hexes.iter().filter_map(|h| ofd_hex(h)).collect()
    };
    let (color_hex, color_hexes, multi_color) = colors_of(hexes, a.multi_color, &names);
    let finish = a
        .finish
        .or((a.glow == Some(true)).then_some(Finish::Glow))
        .or((a.translucent == Some(true)).then_some(Finish::Translucent))
        .or_else(|| Finish::guess(&material_code, &names));
    let (nozzle_temp_min_c, nozzle_temp_max_c) = range(a.nozzle_temp_c);
    let (bed_temp_min_c, bed_temp_max_c) = range(a.bed_temp_c);
    let (print_speed_min_mm_s, print_speed_max_mm_s) = range(a.print_speed_mm_s);
    let mut sizes: Vec<Size> = a
        .sizes
        .iter()
        .filter(|s| s.weight_g > 0.0 && s.diameter_mm > 0.0)
        .map(|s| Size {
            weight_g: s.weight_g,
            diameter_mm: s.diameter_mm,
            tare_g: s.empty_spool_g.filter(|w| *w >= 0.0),
            discontinued: s.discontinued,
            from_id: None,
            barcodes: codes_in(&[Some(serde_json::Value::Array(s.barcodes.clone()))]),
            shared_barcodes: Vec::new(),
        })
        .collect();
    sort_sizes(&mut sizes);
    let mut e = Entry {
        id: a.id,
        source: Source::Rollcall,
        brand_name: brand.to_string(),
        material_code,
        product_name: product.to_string(),
        color_name: color.to_string(),
        color_hex,
        color_hexes,
        multi_color,
        finish,
        nozzle_temp_min_c,
        nozzle_temp_max_c,
        bed_temp_min_c,
        bed_temp_max_c,
        print_speed_min_mm_s,
        print_speed_max_mm_s,
        drying_temp_c: a.drying.as_ref().and_then(|d| d.temp_c).and_then(whole),
        drying_time_min: a.drying.as_ref().and_then(|d| d.time_min).and_then(whole),
        density_g_cm3: a.density_g_cm3.filter(|d| *d > 0.0 && *d < 10.0),
        td_value: a.td_value.filter(|t| *t > 0.0 && *t < 100.0),
        discontinued: a.discontinued,
        sizes,
        haystack: String::new(),
        keys: Vec::new(),
        key_material: material.to_string(),
        line: String::new(),
    };
    e.index();
    Some(e)
}

/// Reads the Rollcall Filament Database's `filaments.json`: its additions
/// as entries, and its corrections. An addition or a field Rollcall can't
/// read is left out, not the whole file.
fn parse_rollcalldb(bytes: &[u8]) -> Result<Parsed> {
    let json: RollcallDb = read_json(bytes)?;
    let mut entries = Vec::with_capacity(json.additions.len());
    for a in json.additions {
        match serde_json::from_value::<Addition>(a) {
            Ok(a) => entries.extend(addition_entry(a)),
            Err(e) => tracing::warn!("Rollcall Filament Database: skipping an addition: {e}"),
        }
    }
    // A code on two additions doesn't say which filament it is.
    share_codes(entries.iter_mut().map(|e| (e.id.as_str(), &mut e.sizes)));
    let mut corrections = Corrections::default();
    let mut unused: Vec<String> = Vec::new();
    for c in json.corrections {
        let c: CorrectionRow = match serde_json::from_value(c) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("Rollcall Filament Database: skipping a correction: {e}");
                continue;
            }
        };
        for (key, value) in &c.fields {
            match changes(key, value) {
                Some(list) => {
                    for change in list {
                        let to = if change.is_identity() {
                            &mut corrections.identity
                        } else {
                            &mut corrections.specs
                        };
                        to.entry(c.upstream_id.clone()).or_default().push(change);
                    }
                }
                None => unused.push(key.clone()),
            }
        }
    }
    // A size's new weight last, so its other changes still find it.
    for f in corrections.specs.values_mut() {
        f.sort_by_key(|c| {
            matches!(
                c,
                Change::Size {
                    change: SizeChange::Weight(_),
                    ..
                }
            )
        });
    }
    if !unused.is_empty() {
        tracing::debug!(
            "Rollcall Filament Database: {} correction fields the catalog doesn't hold: {}",
            unused.len(),
            unused.join(", ")
        );
    }
    let status = Status {
        source: Source::Rollcall,
        name: Source::Rollcall.label(),
        version: json.version,
        generated_at: json.generated_at,
        fetched_at: None,
        entries: 0,
    };
    Ok((entries, status, corrections))
}

/// SpoolmanDB's material names as Rollcall's codes: "Flexible (TPU)" is TPU,
/// "Polycarbonate (PC)" is PC, "PLA+" stays PLA+, and one Rollcall doesn't
/// ship, like "PEKK", is its own code, added to the list when it's used.
fn material_code(name: &str) -> String {
    let name = name.trim();
    let inner = name
        .rfind('(')
        .zip(name.rfind(')'))
        .filter(|(a, b)| a < b)
        .map(|(a, b)| name[a + 1..b].trim())
        .filter(|s| !s.is_empty());
    let name = inner.unwrap_or(name);
    materials::from_text(name).unwrap_or_else(|| name.to_uppercase())
}

/// What a SpoolmanDB row says about the finish, most telling first: it
/// glows, has a pattern, is translucent, or is matte or glossy.
fn spoolman_finish(r: &SpoolmanRow) -> Option<Finish> {
    if r.glow == Some(true) {
        return Some(Finish::Glow);
    }
    match r.pattern.as_deref() {
        Some("sparkle") => return Some(Finish::Sparkle),
        Some("marble") => return Some(Finish::Marble),
        _ => {}
    }
    if r.translucent == Some(true) {
        return Some(Finish::Translucent);
    }
    match r.finish.as_deref() {
        Some("matte") => Some(Finish::Matte),
        Some("glossy") => Some(Finish::Glossy),
        _ => None,
    }
}

/// "013220" or "013220CC" (with alpha) as "#013220".
fn spoolman_hex(h: &str) -> Option<String> {
    let h = h.trim().trim_start_matches('#');
    (matches!(h.len(), 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", h[..6].to_uppercase()))
}

/// The filament's name without the brand in front: "Prusament PLA Blend"
/// from Prusament is "PLA Blend".
fn product_name(brand: &str, name: &str) -> String {
    let name = name.trim();
    let rest = name
        .get(..brand.len())
        .filter(|p| p.eq_ignore_ascii_case(brand))
        .map(|_| {
            name[brand.len()..]
                .trim_start_matches([' ', '-', '_'])
                .trim()
        });
    match rest {
        Some(r) if !r.is_empty() => r.to_string(),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_names_drop_the_brand() {
        assert_eq!(
            product_name("Prusament", "Prusament PLA Blend"),
            "PLA Blend"
        );
        assert_eq!(
            product_name("123-3D", "123-3D Filament PLA"),
            "Filament PLA"
        );
        assert_eq!(product_name("eSUN", "PLA+"), "PLA+");
        assert_eq!(product_name("Sunlu", "Sunlu"), "Sunlu");
    }

    #[test]
    fn spoolmandb_materials_and_colors() {
        assert_eq!(material_code("Flexible (TPU)"), "TPU");
        assert_eq!(material_code("PLA+"), "PLA+");
        assert_eq!(material_code("petg"), "PETG");
        assert_eq!(spoolman_hex("013220").as_deref(), Some("#013220"));
        assert_eq!(spoolman_hex("ffffff80").as_deref(), Some("#FFFFFF"));
        assert_eq!(spoolman_hex("fff"), None);
        assert_eq!(
            match_key("Bambu Lab", "PLA", "Jade White"),
            "bambulab|pla|jadewhite"
        );
        assert_eq!(
            ofd_keys("Polymaker", "PETG", "PolyLite PETG", "Blue"),
            ["polymaker|petg|blue", "polymaker|petg|polyliteblue"]
        );
        assert_eq!(
            match_key("Polymaker", "PETG", "PolyLite™ Blue"),
            "polymaker|petg|polyliteblue",
            "how SpoolmanDB names it"
        );
        assert_eq!(ofd_keys("eSUN", "PLA", "PLA", "Black").len(), 1);
    }

    #[test]
    fn pla_and_pla_plus_are_two_materials() {
        assert_ne!(
            match_key("eSUN", "PLA", "Blue"),
            match_key("eSUN", "PLA+", "Blue")
        );
        assert_eq!(
            match_key("eSUN", "PLA Plus", "Blue"),
            match_key("eSUN", "PLA+", "Blue")
        );
        assert_eq!(match_key("Surplus", "PLA", "Plum"), "surplus|pla|plum");
        assert_eq!(key_material("PLA", "Standard PLA+"), "PLA+");
        assert_eq!(key_material("PLA", "RAPID PLA Plus"), "PLA+");
        assert_eq!(key_material("ABS", "ABS +"), "ABS+");
        assert_eq!(key_material("PLA", "PLA-Silk"), "PLA");
        assert_eq!(key_material("PLA", "PLA Silk+"), "PLA");
        assert_eq!(key_material("PLA+", "PLA"), "PLA+");
        assert_eq!(key_material("", "PLA+"), "");
    }

    #[test]
    fn a_spoolmandb_material_read_as_its_code_keeps_its_plus() {
        let rows = serde_json::json!([
            {"id": "geeetech_abs+_red_1000_175_n", "manufacturer": "GEEETECH", "material": "ABS+",
             "name": "Red", "weight": 1000, "diameter": 1.75},
            {"id": "geeetech_abs_red_1000_175_n", "manufacturer": "GEEETECH", "material": "ABS",
             "name": "Red", "weight": 1000, "diameter": 1.75}
        ]);
        let (entries, _) = parse_spoolmandb(rows.to_string().as_bytes()).unwrap();
        let keys: Vec<&[String]> = entries.iter().map(|e| e.keys.as_slice()).collect();
        assert_eq!(keys, [["geeetech|abs+|red"], ["geeetech|abs|red"]]);
    }

    /// SpoolmanDB's keys, which the Rollcall Filament Database's upstream
    /// check and the frontend's share links make the same way.
    #[test]
    fn spoolmandb_keys_agree_with_the_shared_fixture() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/spoolmandb-keys.json")).unwrap();
        assert!(cases.len() > 5);
        for c in &cases {
            let s = |k: &str| c[k].as_str().unwrap();
            let want: Vec<&str> = c["keys"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                .collect();
            assert_eq!(
                spoolmandb_keys(s("brand"), s("material"), s("written"), s("name")),
                want,
                "{c}"
            );
        }
    }

    /// AzureFilm's "ABS Plus" in Black is "Plus BLACK" of ABS in SpoolmanDB.
    #[test]
    fn a_plus_in_front_of_a_spoolmandb_color_is_the_material() {
        let azure = spoolmandb_keys("AzureFilm", "ABS", "ABS", "Plus BLACK");
        assert!(azure.contains(&ofd_keys("AzureFilm", "ABS", "ABS Plus", "Black")[0]));
        let tecbears = spoolmandb_keys("TECBEARS", "PLA", "PLA", "Plus High Speed Grey");
        assert!(tecbears.contains(&ofd_keys("TECBEARS", "PLA", "Plus High Speed PLA", "Grey")[1]));
    }

    /// The name pairs the Rollcall Filament Database's checks share: its
    /// duplicate check and this catalog must line names up the same way.
    #[test]
    fn match_keys_agree_with_the_shared_fixture() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/match-keys.json")).unwrap();
        assert!(cases.len() > 10);
        for c in &cases {
            let s = |k: &str| c[k].as_str().unwrap();
            let want: Vec<&str> = c["keys"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                .collect();
            let (brand, material, product, color) =
                (s("brand"), s("material"), s("product"), s("color"));
            assert_eq!(ofd_keys(brand, material, product, color), want, "{c}");
            assert_eq!(
                match_key(brand, &key_material(material, product), color),
                want[0],
                "{c}"
            );
        }
    }

    fn fixture(name: &str) -> String {
        format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    /// A catalog of the test files, keeping its copies in a folder of its
    /// own; `rollcall` is the Rollcall Filament Database's file, if any.
    fn test_catalog(name: &str, rollcall: Option<String>) -> (Catalog, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rc-catalog-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let catalog = Catalog::new(CatalogConfig {
            urls: vec![fixture("ofd-all.json")],
            cache: dir.join("catalog.json"),
            spoolmandb_urls: vec![fixture("spoolmandb-filaments.json")],
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: rollcall.into_iter().collect(),
            rollcalldb_cache: dir.join("rollcalldb.json"),
            share_url: None,
        })
        .unwrap();
        (catalog, dir)
    }

    fn with_rollcalldb(name: &str) -> (Catalog, PathBuf) {
        test_catalog(name, Some(fixture("rollcalldb.json")))
    }

    #[tokio::test]
    async fn rollcalldb_additions_are_found() {
        let (catalog, dir) = with_rollcalldb("additions");
        let r = catalog.search("zenith", 10).await.unwrap();
        assert_eq!(r.results.len(), 1);
        let e = &r.results[0];
        assert_eq!(
            e.id,
            "rollcall:data/additions/zenith/petg-hs-deep-blue.json"
        );
        assert_eq!(e.source, Source::Rollcall);
        assert_eq!(
            (e.brand_name.as_str(), e.material_code.as_str()),
            ("Zenith", "PETG")
        );
        assert_eq!(
            (e.product_name.as_str(), e.color_name.as_str()),
            ("PETG HS", "Deep Blue")
        );
        assert_eq!(e.color_hex.as_deref(), Some("#1E3A8A"));
        assert_eq!(e.color_hexes, ["#1E3A8A"]);
        assert_eq!(e.finish, Some(Finish::Glossy));
        assert_eq!(
            (e.nozzle_temp_min_c, e.nozzle_temp_max_c),
            (Some(230), Some(250))
        );
        assert_eq!((e.bed_temp_min_c, e.bed_temp_max_c), (Some(70), Some(85)));
        assert_eq!(
            (e.print_speed_min_mm_s, e.print_speed_max_mm_s),
            (Some(40), Some(300))
        );
        assert_eq!((e.drying_temp_c, e.drying_time_min), (Some(65), Some(240)));
        assert_eq!(e.density_g_cm3, Some(1.27));
        let sizes: Vec<_> = e
            .sizes
            .iter()
            .map(|s| (s.weight_g, s.diameter_mm, s.tare_g, s.discontinued))
            .collect();
        assert_eq!(
            sizes,
            [
                (1000.0, 1.75, Some(150.0), false),
                (250.0, 1.75, None, true)
            ]
        );
        // Also found by its material and color, like any other entry.
        let r = catalog.search("petg deep blue", 10).await.unwrap();
        assert_eq!(r.results.len(), 1);

        let last = r.sources.last().unwrap();
        assert_eq!(r.sources.len(), 3);
        assert_eq!(last.source, Source::Rollcall);
        assert_eq!(last.name, "Rollcall Filament Database");
        assert_eq!(last.version.as_deref(), Some("2026.12.14.1"));
        assert_eq!(last.entries, 2);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn an_addition_upstream_has_fills_its_gaps() {
        let (catalog, dir) = with_rollcalldb("gaps");
        let r = catalog.search("esun black", 10).await.unwrap();
        let black: Vec<&Entry> = r
            .results
            .iter()
            .filter(|e| e.color_name == "Black")
            .collect();
        assert_eq!(black.len(), 1, "{:?}", r.results);
        let e = black[0];
        assert_eq!((e.id.as_str(), e.source), ("v-esun-black", Source::Ofd));
        // What the Open Filament Database has stays; what it lacks is filled in.
        assert_eq!(
            (e.nozzle_temp_min_c, e.nozzle_temp_max_c),
            (Some(205), Some(225))
        );
        assert_eq!((e.drying_temp_c, e.drying_time_min), (Some(55), Some(360)));
        assert_eq!(e.td_value, Some(0.4));
        assert_eq!(e.color_hex.as_deref(), Some("#101010"));
        let sizes: Vec<_> = e
            .sizes
            .iter()
            .map(|s| (s.weight_g, s.diameter_mm, s.tare_g))
            .collect();
        assert_eq!(
            sizes,
            [(1000.0, 1.75, Some(165.0)), (3000.0, 1.75, Some(500.0))]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_spec_correction_changes_its_record() {
        let (catalog, dir) = with_rollcalldb("specs");
        let r = catalog.search("prusa orange", 10).await.unwrap();
        let e = r.results.iter().find(|e| e.id == "v-orange").unwrap();
        assert_eq!(
            (e.nozzle_temp_min_c, e.nozzle_temp_max_c),
            (Some(235), Some(255))
        );
        // Untouched fields stay as the Open Filament Database has them.
        assert_eq!((e.bed_temp_min_c, e.bed_temp_max_c), (Some(70), Some(90)));
        assert_eq!(e.sizes.len(), 1);
        assert_eq!(e.sizes[0].tare_g, Some(200.0));

        // A correction to the SpoolmanDB record of a color shown as the Open
        // Filament Database's still applies.
        let r = catalog.search("prusament galaxy black", 10).await.unwrap();
        let e = r.results.iter().find(|e| e.id == "v-galaxy-black").unwrap();
        assert_eq!(e.td_value, Some(0.5));
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn an_identity_correction_renames_its_record() {
        let (catalog, dir) = with_rollcalldb("identity");
        let r = catalog.search("prusament crystal", 10).await.unwrap();
        assert_eq!(r.results.len(), 1, "{:?}", r.results);
        assert_eq!(r.results[0].id, "v-clear");
        assert_eq!(r.results[0].color_name, "Crystal");
        let r = catalog.search("clear", 10).await.unwrap();
        assert!(
            r.results.iter().all(|e| e.id != "v-clear"),
            "{:?}",
            r.results
        );
        // Searched again, from what's kept: the same.
        let r = catalog.search("crystal", 10).await.unwrap();
        assert_eq!(r.results.len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn without_rollcalldb_results_are_unchanged() {
        let (off, dir) = test_catalog("off", None);
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty-rollcalldb.json");
        std::fs::write(&empty, r#"{"additions":[],"corrections":[]}"#).unwrap();
        let (nothing, dir2) = test_catalog("empty", Some(empty.display().to_string()));
        let (full, dir3) = with_rollcalldb("unchanged");
        for q in ["prusament", "black", "esun", "jade", "polymaker", "pla"] {
            let a = off.search(q, 50).await.unwrap();
            let b = nothing.search(q, 50).await.unwrap();
            assert_eq!(
                serde_json::to_value(&a.results).unwrap(),
                serde_json::to_value(&b.results).unwrap(),
                "{q}"
            );
            assert_eq!(a.sources.len(), 2);
            assert!(a.sources.iter().all(|s| s.source != Source::Rollcall));
        }
        // Colors the Rollcall Filament Database doesn't touch look the same.
        for q in ["jade", "polymaker", "rainbow"] {
            let a = off.search(q, 50).await.unwrap();
            let c = full.search(q, 50).await.unwrap();
            assert_eq!(
                serde_json::to_value(&a.results).unwrap(),
                serde_json::to_value(&c.results).unwrap(),
                "{q}"
            );
        }
        for d in [dir, dir2, dir3] {
            std::fs::remove_dir_all(d).ok();
        }
    }

    /// A correction reaches its color when the search's words match only
    /// the color's record in another source.
    #[tokio::test]
    async fn a_correction_reaches_a_twin_the_words_dont_match() {
        let dir = std::env::temp_dir().join(format!("rc-catalog-twins-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        // SpoolmanDB's names for two Open Filament Database colors: eSUN's
        // without "PLA+", Prusament's with a material name of its own.
        let spoolmandb = dir.join("spoolmandb-in.json");
        std::fs::write(
            &spoolmandb,
            r#"[
  {"id": "esun_pla+_black_1000_175_n", "manufacturer": "eSUN", "name": "Black", "material": "PLA+", "weight": 1000, "diameter": 1.75},
  {"id": "prusament_petg_prusaorange_1000_175_n", "manufacturer": "Prusament", "name": "Prusa Orange", "material": "Polyethylene terephthalate glycol (PETG)", "weight": 1000, "diameter": 1.75}
]"#,
        )
        .unwrap();
        let rollcalldb = dir.join("rollcalldb-in.json");
        std::fs::write(
            &rollcalldb,
            r#"{"additions": [], "corrections": [
  {"upstream_id": "spoolmandb:esun_pla+_black", "fields": {"td_value": 0.7}, "identity": false},
  {"upstream_id": "v-orange", "fields": {"nozzle_temp_c": [235, 255]}, "identity": false}
]}"#,
        )
        .unwrap();
        let catalog = Catalog::new(CatalogConfig {
            urls: vec![fixture("ofd-all.json")],
            cache: dir.join("catalog.json"),
            spoolmandb_urls: vec![spoolmandb.display().to_string()],
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: vec![rollcalldb.display().to_string()],
            rollcalldb_cache: dir.join("rollcalldb.json"),
            share_url: None,
        })
        .unwrap();

        // "pla+" is only in the Open Filament Database's record; the
        // correction names SpoolmanDB's.
        let r = catalog.search("pla+ black", 10).await.unwrap();
        let e = r.results.iter().find(|e| e.color_name == "Black").unwrap();
        assert_eq!(e.id, "v-esun-black");
        assert_eq!(e.td_value, Some(0.7));

        // "polyethylene" is only in SpoolmanDB's record; the correction
        // names the Open Filament Database's.
        let r = catalog.search("polyethylene orange", 10).await.unwrap();
        assert_eq!(r.results.len(), 1, "{:?}", r.results);
        let e = &r.results[0];
        assert_eq!(e.source, Source::SpoolmanDb);
        assert_eq!(
            (e.nozzle_temp_min_c, e.nozzle_temp_max_c),
            (Some(235), Some(255))
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// Two product lines with the same color name share a key without the
    /// line: a correction to one never reaches the other.
    #[tokio::test]
    async fn a_correction_stays_on_its_own_product_line() {
        let dir = std::env::temp_dir().join(format!("rc-catalog-lines-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let ofd = dir.join("ofd-in.json");
        std::fs::write(
            &ofd,
            r#"{
  "brands": [{ "id": "b-pm", "name": "Polymaker" }],
  "materials": [{ "id": "m-petg", "material": "PETG" }],
  "filaments": [
    { "id": "f-lite", "brand_id": "b-pm", "material_id": "m-petg", "name": "PolyLite PETG" },
    { "id": "f-max", "brand_id": "b-pm", "material_id": "m-petg", "name": "PolyMax PETG" }
  ],
  "variants": [
    { "id": "v-lite-blue", "filament_id": "f-lite", "name": "Blue" },
    { "id": "v-max-blue", "filament_id": "f-max", "name": "Blue" }
  ]
}"#,
        )
        .unwrap();
        // SpoolmanDB's plain "Blue" could be either line.
        let spoolmandb = dir.join("spoolmandb-in.json");
        std::fs::write(
            &spoolmandb,
            r#"[{"id": "polymaker_petg_blue_1000_175_n", "manufacturer": "Polymaker", "name": "Blue", "material": "PETG", "weight": 1000, "diameter": 1.75}]"#,
        )
        .unwrap();
        let rollcalldb = dir.join("rollcalldb-in.json");
        std::fs::write(
            &rollcalldb,
            r#"{"additions": [], "corrections": [
  {"upstream_id": "v-max-blue", "fields": {"nozzle_temp_c": [235, 255]}, "identity": false},
  {"upstream_id": "spoolmandb:polymaker_petg_blue", "fields": {"td_value": 4.2}, "identity": false}
]}"#,
        )
        .unwrap();
        let catalog = Catalog::new(CatalogConfig {
            urls: vec![ofd.display().to_string()],
            cache: dir.join("catalog.json"),
            spoolmandb_urls: vec![spoolmandb.display().to_string()],
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: vec![rollcalldb.display().to_string()],
            rollcalldb_cache: dir.join("rollcalldb.json"),
            share_url: None,
        })
        .unwrap();

        let r = catalog.search("polylite blue", 10).await.unwrap();
        assert_eq!(r.results.len(), 1, "{:?}", r.results);
        let e = &r.results[0];
        assert_eq!(e.id, "v-lite-blue");
        assert_eq!((e.nozzle_temp_min_c, e.nozzle_temp_max_c), (None, None));
        assert_eq!(e.td_value, None);

        let r = catalog.search("polymax blue", 10).await.unwrap();
        assert_eq!(r.results.len(), 1, "{:?}", r.results);
        let e = &r.results[0];
        assert_eq!(e.id, "v-max-blue");
        assert_eq!(
            (e.nozzle_temp_min_c, e.nozzle_temp_max_c),
            (Some(235), Some(255))
        );
        assert_eq!(e.td_value, None);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A size the shown record doesn't list, filled in from another
    /// source's record, says which record it came from.
    #[tokio::test]
    async fn a_merged_size_carries_its_origin() {
        let (catalog, dir) = with_rollcalldb("origin");
        let r = catalog.search("esun black", 10).await.unwrap();
        let e = r.results.iter().find(|e| e.color_name == "Black").unwrap();
        assert_eq!(e.id, "v-esun-black");
        let sizes: Vec<_> = e
            .sizes
            .iter()
            .map(|s| (s.weight_g, s.from_id.as_deref()))
            .collect();
        assert_eq!(
            sizes,
            [
                // Its own, with the spool weight filled in.
                (1000.0, None),
                (
                    3000.0,
                    Some("rollcall:data/additions/esun/pla-plus-black.json")
                )
            ]
        );
        // A record alone has only its own sizes.
        let r = catalog.search("zenith", 10).await.unwrap();
        assert!(r.results[0].sizes.iter().all(|s| s.from_id.is_none()));
        std::fs::remove_dir_all(dir).ok();
    }

    /// The same brand, material and color in another named product line
    /// is a filament of its own: an addition of it is its own hit, and
    /// neither's corrections reach the other. The same line, or a record
    /// without one, still merges.
    #[tokio::test]
    async fn another_product_line_is_its_own_hit() {
        let dir = std::env::temp_dir().join(format!("rc-catalog-own-line-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let ofd = dir.join("ofd-in.json");
        std::fs::write(
            &ofd,
            r#"{
  "brands": [{ "id": "b-sunlu", "name": "Sunlu" }],
  "materials": [{ "id": "m-pla", "material": "PLA" }],
  "filaments": [
    { "id": "f-silk", "brand_id": "b-sunlu", "material_id": "m-pla", "name": "Sunlu PLA Silk" }
  ],
  "variants": [
    { "id": "v-silk-black", "filament_id": "f-silk", "name": "Black" },
    { "id": "v-silk-white", "filament_id": "f-silk", "name": "White" }
  ]
}"#,
        )
        .unwrap();
        let spoolmandb = dir.join("spoolmandb-in.json");
        std::fs::write(
            &spoolmandb,
            r#"[{"id": "sunlu_pla_black_1000_175_n", "manufacturer": "Sunlu", "name": "Black", "material": "PLA", "weight": 1000, "diameter": 1.75, "transmission_distance": 0.2}]"#,
        )
        .unwrap();
        let rollcalldb = dir.join("rollcalldb-in.json");
        std::fs::write(
            &rollcalldb,
            r#"{"additions": [
  {"id": "rollcall:data/additions/sunlu/pla-matte-black.json", "brand": "Sunlu", "material": "PLA", "product": "PLA Matte", "color": "Black", "nozzle_temp_c": [200, 220], "sizes": [{"weight_g": 1000, "diameter_mm": 1.75}]},
  {"id": "rollcall:data/additions/sunlu/pla-silk-white.json", "brand": "Sunlu", "material": "PLA", "product": "Sunlu PLA Silk", "color": "White", "density_g_cm3": 1.31, "sizes": [{"weight_g": 1000, "diameter_mm": 1.75}]}
], "corrections": [
  {"upstream_id": "rollcall:data/additions/sunlu/pla-matte-black.json", "fields": {"drying": {"temp_c": 50}}, "identity": false},
  {"upstream_id": "v-silk-black", "fields": {"drying": {"time_min": 480}}, "identity": false}
]}"#,
        )
        .unwrap();
        let catalog = Catalog::new(CatalogConfig {
            urls: vec![ofd.display().to_string()],
            cache: dir.join("catalog.json"),
            spoolmandb_urls: vec![spoolmandb.display().to_string()],
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: vec![rollcalldb.display().to_string()],
            rollcalldb_cache: dir.join("rollcalldb.json"),
            share_url: None,
        })
        .unwrap();

        let r = catalog.search("sunlu black", 10).await.unwrap();
        assert_eq!(r.results.len(), 2, "{:?}", r.results);
        let silk = r.results.iter().find(|e| e.id == "v-silk-black").unwrap();
        let matte = r
            .results
            .iter()
            .find(|e| e.id == "rollcall:data/additions/sunlu/pla-matte-black.json")
            .unwrap();
        assert_eq!(matte.source, Source::Rollcall);
        assert_eq!(matte.product_name, "PLA Matte");
        // SpoolmanDB's plain Black has no line: it merges as before.
        assert_eq!(silk.td_value, Some(0.2));
        // Nothing of the other line's.
        assert_eq!(
            (silk.nozzle_temp_min_c, silk.nozzle_temp_max_c),
            (None, None)
        );
        assert_eq!(
            (matte.nozzle_temp_min_c, matte.nozzle_temp_max_c),
            (Some(200), Some(220))
        );
        assert_eq!(
            (silk.drying_temp_c, silk.drying_time_min),
            (None, Some(480))
        );
        assert_eq!(
            (matte.drying_temp_c, matte.drying_time_min),
            (Some(50), None)
        );

        // The same line fills the gaps of the Open Filament Database's hit.
        let r = catalog.search("sunlu white", 10).await.unwrap();
        assert_eq!(r.results.len(), 1, "{:?}", r.results);
        let e = &r.results[0];
        assert_eq!((e.id.as_str(), e.source), ("v-silk-white", Source::Ofd));
        assert_eq!(e.density_g_cm3, Some(1.31));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn product_lines_compare_like_the_frontend() {
        // The cases of findMatch's tests (frontend/src/lib/util/shareFilament.test.ts).
        assert_eq!(product_line("PLA Matte", "Sunlu", "PLA"), "matte");
        assert_eq!(product_line("Sunlu PLA Matte", "Sunlu", "PLA"), "matte");
        assert_eq!(product_line("PLA Silk", "SUNLU", "pla"), "silk");
        assert_eq!(product_line("PLA Basic", "Sunlu", "PLA"), "basic");
        assert_eq!(product_line("Bambu PLA Silk+", "Bambu Lab", "PLA"), "silk+");
        assert_eq!(product_line("PLA Plus", "ELEGOO", "PLA"), "");
        assert_eq!(product_line("PLA +", "ELEGOO", "PLA"), "");
        assert_eq!(product_line("Silk PLA+", "SUNLU", "PLA"), "silk");
        assert_eq!(product_line("PLA+ Pro", "eSUN", "PLA+"), "pro");
        assert_eq!(product_line("PLA", "Sunlu", "PLA"), "");
        assert_eq!(product_line("", "Sunlu", "PLA"), "");
        assert!(same_line("", "matte") && same_line("matte", "") && same_line("silk", "silk"));
        assert!(!same_line("silk", "matte"));
    }

    #[test]
    fn rollcalldb_corrections_are_read() {
        let bytes = std::fs::read(fixture("rollcalldb.json")).unwrap();
        let (entries, status, corrections) = parse_rollcalldb(&bytes).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(status.version.as_deref(), Some("2026.12.14.1"));
        assert_eq!(
            status.generated_at.as_deref(),
            Some("2026-12-14T09:30:00.000Z")
        );
        assert_eq!(corrections.identity.keys().collect::<Vec<_>>(), ["v-clear"]);
        // The barcode and abrasive fields have nowhere to go yet.
        assert_eq!(corrections.specs["v-orange"].len(), 2);
        assert_eq!(
            corrections.specs["spoolmandb:prusament_pla_galaxyblack"].len(),
            1
        );
        assert!(parse_rollcalldb(b"{").is_err());
    }

    #[test]
    fn reads_codes_in_every_shape_ofd_uses() {
        use serde_json::json;
        let codes = codes_in(&[
            Some(json!("6938936716518")),
            Some(json!(["4062497001232", "", "6938936716518"])),
            Some(json!(712345678904u64)),
            Some(json!("not a/code")),
            None,
        ]);
        assert_eq!(codes, ["6938936716518", "4062497001232", "0712345678904"]);
    }

    #[test]
    fn keeps_only_codes_a_scanner_reads() {
        use serde_json::json;
        let read = |v: serde_json::Value| codes_in(&[Some(v)]);
        // Placeholders and junk aren't codes.
        for junk in ["TBD", "none", "0", "-", "n/a", "12345", "6938936716519"] {
            assert!(read(json!(junk)).is_empty(), "{junk}");
        }
        // Written with dashes or spaces, it's the code.
        assert_eq!(read(json!("693-8936716518")), ["6938936716518"]);
        assert_eq!(read(json!(" 693 8936 716518 ")), ["6938936716518"]);
        // A GTIN-14 that's an EAN-13 with a 0 in front is the EAN-13; one
        // that isn't (a case's) stays as it is.
        assert_eq!(read(json!("08594173675339")), ["8594173675339"]);
        assert_eq!(read(json!("18594173675336")), ["18594173675336"]);
        // A UPC-A written as a number lost its leading 0.
        assert_eq!(read(json!(12345678905u64)), ["0012345678905"]);
        // And an EAN-8 its own.
        assert_eq!(read(json!("96385074")), ["96385074"]);
        assert_eq!(read(json!(2345673u64)), ["02345673"]);
    }

    #[tokio::test]
    async fn reads_rollcalldb_barcodes() {
        let (catalog, dir) = with_rollcalldb("barcodes");
        let r = catalog.search("zenith", 10).await.unwrap();
        assert_eq!(r.results[0].sizes[0].barcodes, ["6938936716518"]);
        assert_eq!(
            catalog.by_barcode("6938936716518").await[0].0.brand_name,
            "Zenith"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_code_on_two_entries_isnt_a_sizes_own() {
        let (catalog, dir) = test_catalog("shared-code", None);
        let r = catalog.search("black", 50).await.unwrap();
        let esun = r.results.iter().find(|e| e.brand_name == "eSUN").unwrap();
        assert!(esun.sizes.iter().all(|s| s.barcodes.is_empty()));
        let found = catalog.by_barcode("5901234123457").await;
        let mut ids: Vec<&str> = found.iter().map(|(e, _)| e.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids.len(), 2, "{ids:?}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_code_on_two_additions_isnt_either_ones_own() {
        let (entries, ..) = parse_rollcalldb(
            br#"{"additions": [
  {"id": "rollcall:a.json", "brand": "Zenith", "material": "PLA", "color": "Red", "sizes": [{"weight_g": 1000, "diameter_mm": 1.75, "barcodes": ["6938936716518", "4062497001232"]}]},
  {"id": "rollcall:b.json", "brand": "Zenith", "material": "PLA", "color": "Blue", "sizes": [{"weight_g": 1000, "diameter_mm": 1.75, "barcodes": ["6938936716518"]}]}
], "corrections": []}"#,
        )
        .unwrap();
        assert_eq!(entries[0].sizes[0].barcodes, ["4062497001232"]);
        assert_eq!(entries[0].sizes[0].shared_barcodes, ["6938936716518"]);
        assert!(entries[1].sizes[0].barcodes.is_empty());
    }

    #[test]
    fn a_scan_offers_every_size_with_the_code() {
        let (mut entries, status, _) = parse_rollcalldb(
            br#"{"additions": [
  {"id": "rollcall:a.json", "brand": "Zenith", "material": "PLA", "color": "Red", "sizes": [
    {"weight_g": 1000, "diameter_mm": 1.75, "barcodes": ["6938936716518"]},
    {"weight_g": 3000, "diameter_mm": 1.75, "barcodes": ["6938936716518"]}
  ]}
], "corrections": []}"#,
        )
        .unwrap();
        for e in &mut entries {
            e.index();
        }
        let loaded = Arc::new(Loaded {
            entries: Arc::new(entries),
            status,
            corrections: Corrections::default(),
            fetched: SystemTime::now(),
        });
        let view = View::new(vec![loaded]);
        let mut weights: Vec<f64> = view
            .by_barcode("6938936716518")
            .iter()
            .map(|(_, s)| s.weight_g)
            .collect();
        weights.sort_by(f64::total_cmp);
        assert_eq!(weights, [1000.0, 3000.0]);
    }

    #[tokio::test]
    async fn by_barcode_finds_the_entry_and_size() {
        let (catalog, dir) = test_catalog("by-barcode", None);
        catalog.search("black", 50).await.unwrap();
        let found = catalog.by_barcode("8594173675339").await;
        assert_eq!(found.len(), 1);
        let (e, size) = &found[0];
        assert_eq!(e.color_name, "Galaxy Black");
        assert_eq!((size.weight_g, size.diameter_mm), (1000.0, 1.75));
        assert_eq!(size.tare_g, Some(193.0));
        assert_eq!(size.barcodes, ["8594173675339"]);
        assert!(catalog.by_barcode("0000000000017").await.is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_scan_fills_in_from_the_other_sources_as_a_search_does() {
        let (catalog, dir) = test_catalog("by-barcode-merged", None);
        let searched = catalog.search("prusament galaxy black", 5).await.unwrap();
        let hit = &searched.results[0];
        let found = catalog.by_barcode("8594173675339").await;
        let (e, _) = &found[0];
        assert_eq!(e.td_value, Some(0.3), "filled in from SpoolmanDB");
        assert_eq!(e.sizes.len(), hit.sizes.len(), "with SpoolmanDB's sizes");
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            serde_json::to_value(hit).unwrap()
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_scan_joins_one_product_line_as_a_search_does() {
        let dir = std::env::temp_dir().join(format!("rc-catalog-scan-line-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let ofd = dir.join("ofd-in.json");
        std::fs::write(
            &ofd,
            r#"{
  "brands": [{ "id": "b-sunlu", "name": "Sunlu" }],
  "materials": [{ "id": "m-pla", "material": "PLA" }],
  "filaments": [
    { "id": "f-silk", "brand_id": "b-sunlu", "material_id": "m-pla", "name": "Sunlu PLA Silk" },
    { "id": "f-matte", "brand_id": "b-sunlu", "material_id": "m-pla", "name": "Sunlu PLA Matte" }
  ],
  "variants": [
    { "id": "v-silk-black", "filament_id": "f-silk", "name": "Black" },
    { "id": "v-matte-black", "filament_id": "f-matte", "name": "Black" }
  ],
  "sizes": [
    { "variant_id": "v-silk-black", "filament_weight": 1000, "diameter": 1.75 },
    { "variant_id": "v-matte-black", "filament_weight": 250, "diameter": 1.75 }
  ]
}"#,
        )
        .unwrap();
        let spoolmandb = dir.join("spoolmandb-in.json");
        std::fs::write(&spoolmandb, "[]").unwrap();
        let rollcalldb = dir.join("rollcalldb-in.json");
        std::fs::write(
            &rollcalldb,
            r#"{"additions": [
  {"id": "rollcall:data/additions/sunlu/pla-black.json", "brand": "Sunlu", "material": "PLA", "product": "PLA", "color": "Black", "sizes": [{"weight_g": 500, "diameter_mm": 1.75, "barcodes": ["6938936716518"]}]}
], "corrections": []}"#,
        )
        .unwrap();
        let catalog = Catalog::new(CatalogConfig {
            urls: vec![ofd.display().to_string()],
            cache: dir.join("catalog.json"),
            spoolmandb_urls: vec![spoolmandb.display().to_string()],
            spoolmandb_cache: dir.join("spoolmandb.json"),
            rollcalldb_urls: vec![rollcalldb.display().to_string()],
            rollcalldb_cache: dir.join("rollcalldb.json"),
            share_url: None,
        })
        .unwrap();
        catalog.search("sunlu", 10).await.unwrap();
        let found = catalog.by_barcode("6938936716518").await;
        assert_eq!(found.len(), 1, "{found:?}");
        let weights: Vec<f64> = found[0].0.sizes.iter().map(|s| s.weight_g).collect();
        // The silk's 1 kg or the matte's 250 g, never both lines at once.
        assert!(
            !(weights.contains(&1000.0) && weights.contains(&250.0)),
            "{weights:?}"
        );
        assert_eq!(found[0].1.weight_g, 500.0);
        std::fs::remove_dir_all(dir).ok();
    }

    /// The brands to find on a label: the fixed list until a source is
    /// loaded, then every loaded source's too, built once per load.
    #[tokio::test]
    async fn brands_come_from_every_loaded_source() {
        let (catalog, dir) = with_rollcalldb("brands");
        let before = catalog.brands().await;
        assert_eq!(before.find_in_text("ZENITH PETG HS"), None);
        assert_eq!(before.find_in_text("eSUN PLA+"), Some("eSUN"));
        catalog.search("zenith", 10).await.unwrap();
        let held: Vec<usize> = catalog
            .feeds
            .iter()
            .map(|f| Arc::strong_count(&f.current().unwrap()))
            .collect();
        let after = catalog.brands().await;
        // The Rollcall Filament Database's and SpoolmanDB's.
        assert_eq!(after.find_in_text("ZENITH PETG HS"), Some("Zenith"));
        assert_eq!(after.find_in_text("extrudr PCTG"), Some("Extrudr"));
        assert!(Arc::ptr_eq(&after, &catalog.brands().await));
        // The index doesn't keep a source loaded after it's refreshed.
        let now: Vec<usize> = catalog
            .feeds
            .iter()
            .map(|f| Arc::strong_count(&f.current().unwrap()))
            .collect();
        assert_eq!(held, now);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Reads at once that find no index build it once, and share it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_reads_build_the_brands_once() {
        let (catalog, dir) = with_rollcalldb("brands-once");
        catalog.search("zenith", 10).await.unwrap();
        let catalog = Arc::new(catalog);
        let reads = (0..8).map(|_| {
            let c = catalog.clone();
            tokio::spawn(async move { c.brands().await })
        });
        let got: Vec<Arc<BrandIndex>> = futures_util::future::join_all(reads)
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();
        for index in &got {
            assert!(Arc::ptr_eq(index, &got[0]));
        }
        assert!(Arc::ptr_eq(&got[0], &catalog.brands().await));
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn loads_in_the_background_when_asked() {
        let (catalog, dir) = test_catalog("load-at-start", None);
        catalog.load();
        let mut loaded = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            loaded = catalog.feeds.iter().all(|f| f.current().is_some());
            if loaded {
                break;
            }
        }
        assert!(loaded, "every source loaded without a search or scan");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_scan_doesnt_wait_for_the_catalog() {
        let (catalog, dir) = test_catalog("not-loaded", None);
        // Nothing loaded: no match, and the load starts in the background.
        assert!(catalog.by_barcode("8594173675339").await.is_empty());
        let mut found = Vec::new();
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            found = catalog.by_barcode("8594173675339").await;
            if !found.is_empty() {
                break;
            }
        }
        assert_eq!(found.len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
