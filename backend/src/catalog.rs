//! The community filament catalog, searched in memory to fill in a new
//! spool. It has two sources, both MIT licensed:
//!
//! - the Open Filament Database (<https://openfilamentdatabase.org>), read
//!   from its daily `all.json.gz` build, and
//! - SpoolmanDB (<https://github.com/Donkie/SpoolmanDB>), read from its
//!   compiled `filaments.json`. Only the data file is used; Rollcall doesn't
//!   talk to Spoolman.
//!
//! Each file is downloaded when someone first searches, kept on disk
//! (`CATALOG_CACHE`, `SPOOLMANDB_CACHE`), and refreshed in the background
//! once a day. If no address answers, the last copy is used, and a search
//! works as long as one source has loaded. A color in both sources shows
//! once: the Open Filament Database's entry, with gaps filled in from
//! SpoolmanDB.

use crate::{
    config::CatalogConfig,
    materials,
    models::{Finish, MAX_COLORS, MultiColor},
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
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

/// Where an entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogSource)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The Open Filament Database.
    Ofd,
    SpoolmanDb,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Ofd => "Open Filament Database",
            Source::SpoolmanDb => "SpoolmanDB",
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
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CatalogSize)]
pub struct Size {
    pub weight_g: f64,
    pub diameter_mm: f64,
    /// The empty spool's weight, when known.
    pub tare_g: Option<f64>,
    pub discontinued: bool,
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
    /// "Open Filament Database" or "SpoolmanDB".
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
    entries: Vec<Entry>,
    status: Status,
    fetched: SystemTime,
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

pub struct Catalog {
    client: reqwest::Client,
    /// In order of preference: the first wins when a color is in two.
    feeds: Vec<Arc<Feed>>,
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
        Ok(Self { client, feeds })
    }

    pub fn enabled(&self) -> bool {
        !self.feeds.is_empty()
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

        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<(i32, Entry)> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        if !words.is_empty() {
            for c in &catalogs {
                for e in c
                    .entries
                    .iter()
                    .filter(|e| words.iter().all(|w| e.haystack.contains(w.as_str())))
                {
                    let score = score(e, &words);
                    match e.keys.iter().find_map(|k| seen.get(k)) {
                        Some(&i) => {
                            let hit = &mut hits[i];
                            hit.0 = hit.0.max(score);
                            fill_in(&mut hit.1, e);
                        }
                        None => {
                            for k in &e.keys {
                                seen.insert(k.clone(), hits.len());
                            }
                            hits.push((score, e.clone()));
                        }
                    }
                }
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
        let sources: Vec<Status> = catalogs.iter().map(|c| c.status.clone()).collect();
        Ok(SearchResult {
            results: hits.into_iter().take(limit).map(|(_, e)| e).collect(),
            status: sources[0].clone(),
            sources,
        })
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
    async fn parse(&self, bytes: Vec<u8>) -> Result<((Vec<Entry>, Status), Vec<u8>)> {
        let source = self.source;
        tokio::task::spawn_blocking(move || {
            let read = match source {
                Source::Ofd => parse(&bytes),
                Source::SpoolmanDb => parse_spoolmandb(&bytes),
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

    fn set(&self, (entries, mut status): (Vec<Entry>, Status), fetched: SystemTime) -> Result<()> {
        status.entries = entries.len();
        status.fetched_at = Some(DateTime::<Utc>::from(fetched));
        *self.loaded.write().expect("catalog lock") = Some(Arc::new(Loaded {
            entries,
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
/// values, and sizes it doesn't list.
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
            Some(t) if t.tare_g.is_none() => t.tare_g = s.tare_g,
            Some(_) => {}
            None => e.sizes.push(s.clone()),
        }
    }
    sort_sizes(&mut e.sizes);
}

/// Brand, material and color with only letters and digits, lowercase: the
/// same color in two sources has the same key.
fn match_key(brand: &str, material: &str, color: &str) -> String {
    [brand, material, color]
        .iter()
        .map(|p| {
            p.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// An Open Filament Database color's keys: by its name, and by its product
/// line and name without the material ("PolyLite PETG", "Blue" is also
/// "PolyLite Blue").
fn ofd_keys(brand: &str, material: &str, product: &str, color: &str) -> Vec<String> {
    let mut keys = vec![match_key(brand, material, color)];
    let line: Vec<&str> = product
        .split_whitespace()
        .filter(|w| !w.eq_ignore_ascii_case(material))
        .collect();
    if !line.is_empty() {
        keys.push(match_key(
            brand,
            material,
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
        });
    }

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
            }),
            _ => None,
        };
        // The row id ends with the weight, diameter and spool type.
        let color_id = r.id.rsplitn(4, '_').last().unwrap_or(&r.id);
        let key = match_key(brand, &material, name);
        if let Some(&i) = index.get(&key) {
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
        index.insert(key.clone(), entries.len());
        entries.push(Entry {
            id: format!("spoolmandb:{color_id}"),
            source: Source::SpoolmanDb,
            haystack: format!("{brand} {} {} {name}", r.material, material).to_lowercase(),
            keys: vec![key],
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
}
