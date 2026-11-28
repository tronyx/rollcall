//! The community filament catalog: the Open Filament Database
//! (<https://openfilamentdatabase.org>, MIT license), read from its daily
//! `all.json.gz` build and searched in memory to fill in a new spool.
//!
//! The file is downloaded when someone first searches, kept on disk at
//! `CATALOG_CACHE`, and refreshed in the background once a day. If no
//! address answers, the last copy is used.

use crate::config::CatalogConfig;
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

/// One color of one filament, with the spool sizes it comes in.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// The Open Filament Database's id for this color.
    pub id: String,
    pub brand_name: String,
    pub material_code: String,
    pub product_name: String,
    pub color_name: String,
    pub color_hex: Option<String>,
    pub nozzle_temp_min_c: Option<i32>,
    pub nozzle_temp_max_c: Option<i32>,
    pub bed_temp_min_c: Option<i32>,
    pub bed_temp_max_c: Option<i32>,
    pub print_speed_min_mm_s: Option<i32>,
    pub print_speed_max_mm_s: Option<i32>,
    pub drying_temp_c: Option<i32>,
    pub drying_time_min: Option<i32>,
    pub density_g_cm3: Option<f64>,
    pub discontinued: bool,
    pub sizes: Vec<Size>,
    /// Lowercase brand, material, product and color, for searching.
    #[serde(skip)]
    haystack: String,
}

#[derive(Debug, Clone, Serialize)]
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
    pub status: Status,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// The catalog's own version, like `2026.11.28`.
    pub version: Option<String>,
    pub generated_at: Option<String>,
    /// When this copy was downloaded.
    pub fetched_at: Option<DateTime<Utc>>,
    /// The number of colors.
    pub entries: usize,
}

impl Loaded {
    fn matched(&self, (i, weight, diameter): (usize, f64, f64)) -> BarcodeMatch {
        let entry = self.entries[i].clone();
        let size = entry
            .sizes
            .iter()
            .find(|s| s.weight_g == weight && s.diameter_mm == diameter)
            .cloned();
        BarcodeMatch { entry, size }
    }
}

struct Loaded {
    entries: Vec<Entry>,
    /// Barcode (as [`normalize_barcode`] gives it) to the color and the size.
    barcodes: HashMap<String, (usize, f64, f64)>,
    /// The maker's own code for a size (uppercase), like Bambu Lab's
    /// `11802`, when only one color has it.
    articles: HashMap<String, (usize, f64, f64)>,
    status: Status,
    fetched: SystemTime,
}

/// What a barcode is in the catalog: one color, in one size.
#[derive(Debug, Clone, Serialize)]
pub struct BarcodeMatch {
    pub entry: Entry,
    pub size: Option<Size>,
}

/// The digits of a UPC or EAN code, as 13 digits when it's a UPC-A, EAN-13
/// or GTIN-14 with a leading zero, so the same box matches however it was
/// written. `None` if it isn't a barcode number with a valid check digit.
pub fn normalize_barcode(code: &str) -> Option<String> {
    let digits: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let code = match digits.len() {
        8 | 13 => digits,
        12 => format!("0{digits}"),
        14 if digits.starts_with('0') => digits[1..].to_string(),
        14 => digits,
        _ => return None,
    };
    check_digit_ok(&code).then_some(code)
}

/// A code read off a box: a retail barcode number, or any other code the
/// maker printed (a Code 128 label, an article number).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxCode {
    /// A UPC or EAN, as [`normalize_barcode`] gives it.
    Gtin(String),
    /// Anything else, trimmed and uppercase.
    Other(String),
}

impl BoxCode {
    pub fn as_str(&self) -> &str {
        match self {
            BoxCode::Gtin(c) | BoxCode::Other(c) => c,
        }
    }
}

/// A code worth looking up: a retail barcode number when it is one, else
/// 1 to 64 letters, digits and `-_./`. Digits that look like a barcode but
/// fail the check digit are refused, since they're most likely misread.
pub fn normalize_code(code: &str) -> Option<BoxCode> {
    let code = code.trim();
    if let Some(gtin) = normalize_barcode(code) {
        return Some(BoxCode::Gtin(gtin));
    }
    let compact: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if compact.bytes().all(|b| b.is_ascii_digit()) && matches!(compact.len(), 8 | 12 | 13 | 14) {
        return None;
    }
    let ok = (1..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
    ok.then(|| BoxCode::Other(code.to_ascii_uppercase()))
}

/// The GS1 check digit: the last digit makes the weighted sum a multiple of 10.
fn check_digit_ok(code: &str) -> bool {
    let d: Vec<u32> = code.bytes().map(|b| u32::from(b - b'0')).collect();
    let (body, check) = d.split_at(d.len() - 1);
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| if i % 2 == 0 { v * 3 } else { *v })
        .sum();
    (10 - sum % 10) % 10 == check[0]
}

pub struct Catalog {
    config: CatalogConfig,
    client: reqwest::Client,
    loaded: RwLock<Option<Arc<Loaded>>>,
    /// One download at a time.
    refreshing: Mutex<()>,
}

impl Catalog {
    pub fn new(config: CatalogConfig) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self {
            config,
            client,
            loaded: RwLock::new(None),
            refreshing: Mutex::new(()),
        })
    }

    pub fn enabled(&self) -> bool {
        !self.config.urls.is_empty()
    }

    fn current(&self) -> Option<Arc<Loaded>> {
        self.loaded.read().expect("catalog lock").clone()
    }

    /// The catalog, loading it first if there's none yet. A stale copy is
    /// returned at once and refreshed in the background.
    async fn get(self: &Arc<Self>) -> Result<Arc<Loaded>> {
        if let Some(c) = self.current() {
            if age(c.fetched) > MAX_AGE {
                let me = self.clone();
                tokio::spawn(async move {
                    if let Err(e) = me.refresh(false).await {
                        tracing::warn!("could not refresh the filament catalog: {e:#}");
                    }
                });
            }
            return Ok(c);
        }
        self.refresh(true).await?;
        self.current()
            .ok_or_else(|| anyhow!("the filament catalog isn't loaded"))
    }

    /// Loads the cached copy if it's fresh (or `use_stale_cache` and there's
    /// nothing else), else downloads a new one.
    async fn refresh(&self, use_stale_cache: bool) -> Result<()> {
        let _one = self.refreshing.lock().await;
        // Someone else may have just finished.
        if self.current().is_some_and(|c| age(c.fetched) <= MAX_AGE) {
            return Ok(());
        }
        let cache = self.config.cache.clone();
        let cached_at = tokio::fs::metadata(&cache)
            .await
            .and_then(|m| m.modified())
            .ok();
        if self.current().is_none()
            && let Some(at) = cached_at.filter(|at| age(*at) <= MAX_AGE)
        {
            match read_file(&cache).await.and_then(|b| parse(&b)) {
                Ok(c) => return self.set(c, at),
                Err(e) => tracing::warn!("ignoring the cached filament catalog: {e:#}"),
            }
        }

        let mut errors = Vec::new();
        for url in &self.config.urls {
            match self.download(url).await.and_then(|b| Ok((parse(&b)?, b))) {
                Ok((c, bytes)) => {
                    tracing::info!(
                        "loaded the filament catalog from {url}: {} colors",
                        c.entries.len()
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
            && let Ok(c) = read_file(&cache).await.and_then(|b| parse(&b))
        {
            tracing::warn!(
                "using an old copy of the filament catalog: {}",
                errors.join("; ")
            );
            return self.set(c, at);
        }
        bail!("{}", errors.join("; "))
    }

    fn set(
        &self,
        Parsed {
            entries,
            barcodes,
            articles,
            mut status,
        }: Parsed,
        fetched: SystemTime,
    ) -> Result<()> {
        status.entries = entries.len();
        status.fetched_at = Some(DateTime::<Utc>::from(fetched));
        *self.loaded.write().expect("catalog lock") = Some(Arc::new(Loaded {
            entries,
            barcodes,
            articles,
            status,
            fetched,
        }));
        Ok(())
    }

    /// The bytes at `url`, or in the local file it names.
    async fn download(&self, url: &str) -> Result<Vec<u8>> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return read_file(Path::new(url.strip_prefix("file://").unwrap_or(url))).await;
        }
        let mut res = self.client.get(url).send().await?.error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_DOWNLOAD {
                bail!("larger than {} MB", MAX_DOWNLOAD / 1024 / 1024);
            }
        }
        Ok(body)
    }

    /// The color and size a box's barcode belongs to, if the catalog knows it.
    /// `code` is already normalized.
    pub async fn barcode(self: &Arc<Self>, code: &str) -> Result<Option<BarcodeMatch>> {
        let c = self.get().await?;
        Ok(c.barcodes.get(code).map(|&m| c.matched(m)))
    }

    /// The color and size a maker's own code (like Bambu Lab's `11802`)
    /// belongs to. `code` is uppercase.
    pub async fn article(self: &Arc<Self>, code: &str) -> Result<Option<BarcodeMatch>> {
        let c = self.get().await?;
        Ok(c.articles.get(code).map(|&m| c.matched(m)))
    }

    /// A box code of either kind.
    pub async fn code(self: &Arc<Self>, code: &BoxCode) -> Result<Option<BarcodeMatch>> {
        match code {
            BoxCode::Gtin(g) => self.barcode(g).await,
            BoxCode::Other(o) => self.article(o).await,
        }
    }

    /// Up to `limit` colors matching every word of `query`, best first.
    pub async fn search(self: &Arc<Self>, query: &str, limit: usize) -> Result<SearchResult> {
        let c = self.get().await?;
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<(i32, &Entry)> = if words.is_empty() {
            Vec::new()
        } else {
            c.entries
                .iter()
                .filter(|e| words.iter().all(|w| e.haystack.contains(w.as_str())))
                .map(|e| (score(e, &words), e))
                .collect()
        };
        hits.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.brand_name.cmp(&b.1.brand_name))
                .then_with(|| a.1.product_name.cmp(&b.1.product_name))
                .then_with(|| a.1.color_name.cmp(&b.1.color_name))
        });
        Ok(SearchResult {
            results: hits
                .into_iter()
                .take(limit)
                .map(|(_, e)| e.clone())
                .collect(),
            status: c.status.clone(),
        })
    }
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
    color_hex: Option<String>,
    #[serde(default)]
    discontinued: bool,
}

#[derive(Deserialize)]
struct SizeRow {
    variant_id: String,
    filament_weight: Option<f64>,
    diameter: Option<f64>,
    empty_spool_weight: Option<f64>,
    gtin: Option<String>,
    barcode_identifier: Option<String>,
    article_number: Option<String>,
    #[serde(default)]
    discontinued: bool,
}

struct Parsed {
    entries: Vec<Entry>,
    barcodes: HashMap<String, (usize, f64, f64)>,
    articles: HashMap<String, (usize, f64, f64)>,
    status: Status,
}

/// Unpacks (if gzipped) and reads a catalog file into one entry per color.
fn parse(bytes: &[u8]) -> Result<Parsed> {
    let json: All = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = Vec::new();
        GzDecoder::new(bytes)
            .take(MAX_JSON)
            .read_to_end(&mut text)
            .context("unpacking")?;
        serde_json::from_slice(&text)
    } else {
        serde_json::from_slice(bytes)
    }
    .context("reading the catalog")?;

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
    // Barcode to variant and size, before the variants have their index.
    let mut codes: HashMap<String, (&str, f64, f64)> = HashMap::new();
    // Article numbers; `None` once two colors share one.
    let mut article_codes: HashMap<String, Option<(&str, f64, f64)>> = HashMap::new();
    for s in &json.sizes {
        let (Some(weight_g), Some(diameter_mm)) = (s.filament_weight, s.diameter) else {
            continue;
        };
        for code in [&s.gtin, &s.barcode_identifier]
            .into_iter()
            .flatten()
            .filter_map(|c| normalize_barcode(c))
        {
            // The first listing of a code wins.
            codes
                .entry(code)
                .or_insert((s.variant_id.as_str(), weight_g, diameter_mm));
        }
        if let Some(BoxCode::Other(a)) = s.article_number.as_deref().and_then(normalize_code) {
            let here = (s.variant_id.as_str(), weight_g, diameter_mm);
            article_codes
                .entry(a)
                .and_modify(|seen| {
                    if seen.is_some_and(|v| v.0 != here.0) {
                        *seen = None;
                    }
                })
                .or_insert(Some(here));
        }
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
    let mut index: HashMap<&str, usize> = HashMap::new();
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
        // Sizes still sold first, then 1.75 mm before thicker, and the usual
        // 1 kg before others; the same size listed twice keeps its spool weight.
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
        let haystack = format!("{brand} {material} {product} {}", v.name).to_lowercase();
        index.insert(v.id.as_str(), entries.len());
        entries.push(Entry {
            id: v.id.clone(),
            brand_name: brand.to_string(),
            material_code: material.to_uppercase(),
            product_name: product,
            color_name: v.name.clone(),
            color_hex: v
                .color_hex
                .as_deref()
                .filter(|h| {
                    h.len() == 7
                        && h.starts_with('#')
                        && h[1..].chars().all(|c| c.is_ascii_hexdigit())
                })
                .map(str::to_uppercase),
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
            discontinued: v.discontinued || f.discontinued,
            sizes,
            haystack,
        });
    }
    if entries.is_empty() {
        bail!("the catalog has no filaments");
    }
    let barcodes = codes
        .into_iter()
        .filter_map(|(code, (variant, w, d))| Some((code, (*index.get(variant)?, w, d))))
        .collect();
    let articles = article_codes
        .into_iter()
        .filter_map(|(code, m)| {
            let (variant, w, d) = m?;
            Some((code, (*index.get(variant)?, w, d)))
        })
        .collect();
    let status = Status {
        version: json.version,
        generated_at: json.generated_at,
        fetched_at: None,
        entries: 0,
    };
    Ok(Parsed {
        entries,
        barcodes,
        articles,
        status,
    })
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
    fn barcodes_normalize() {
        // A UPC-A and the same code as EAN-13 and GTIN-14.
        assert_eq!(
            normalize_barcode("793897749366").as_deref(),
            Some("0793897749366")
        );
        assert_eq!(
            normalize_barcode("0793897749366").as_deref(),
            Some("0793897749366")
        );
        assert_eq!(
            normalize_barcode("00793897749366").as_deref(),
            Some("0793897749366")
        );
        assert_eq!(
            normalize_barcode(" 5060665813013 ").as_deref(),
            Some("5060665813013")
        );
        assert_eq!(normalize_barcode("96385074").as_deref(), Some("96385074"));
        // Wrong check digit, letters, wrong length.
        assert_eq!(normalize_barcode("793897749367"), None);
        assert_eq!(normalize_barcode("79389774936A"), None);
        assert_eq!(normalize_barcode("12345"), None);
    }

    #[test]
    fn other_codes_are_kept() {
        assert_eq!(
            normalize_code("6977252427531"),
            Some(BoxCode::Gtin("6977252427531".into()))
        );
        assert_eq!(
            normalize_code(" 03760505a "),
            Some(BoxCode::Other("03760505A".into()))
        );
        assert_eq!(
            normalize_code("11802"),
            Some(BoxCode::Other("11802".into()))
        );
        assert_eq!(
            normalize_code("A01-N0-1.75-1000-SPLFREE"),
            Some(BoxCode::Other("A01-N0-1.75-1000-SPLFREE".into()))
        );
        // A misread barcode number, spaces, or something too long.
        assert_eq!(normalize_code("793897749367"), None);
        assert_eq!(normalize_code("two words"), None);
        assert_eq!(normalize_code(&"X".repeat(65)), None);
    }
}
