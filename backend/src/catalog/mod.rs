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
//!
//! The Rollcall Filament Database also publishes where each color is on its
//! maker's own site (`links.json`, kept at `ROLLCALLDB_LINKS_CACHE`), for
//! "Find it". See `links.rs`.

mod cache;
mod corrections;
mod links;
mod names;
mod ofd;
mod rollcalldb;
mod search;
mod spoolmandb;

use crate::{
    config::CatalogConfig,
    materials,
    models::{Finish, MultiColor},
    scraper::brands::BrandIndex,
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock, Weak},
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;

use cache::Feed;
use names::{ofd_keys, product_line, same_line, spoolmandb_keys};
use search::{View, fill_in, score};

use links::MakerPages;

pub use corrections::{Change, Corrections, Fields, SizeChange};
pub use links::{MakerPage, Named};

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

pub(super) struct Loaded {
    entries: Arc<Vec<Entry>>,
    /// The Rollcall Filament Database's fixes to the other sources' records.
    corrections: Corrections,
    status: Status,
    fetched: SystemTime,
}

/// What one source's file holds.
pub(super) type Parsed = (Vec<Entry>, Status, Corrections);

/// A brand index and the sources it was made of, not kept loaded by it.
type Brands = (Vec<Weak<Loaded>>, Arc<BrandIndex>);

pub struct Catalog {
    client: reqwest::Client,
    /// In order of preference: the first wins when a color is in two.
    feeds: Vec<Arc<Feed>>,
    /// The makers' product pages, unless turned off.
    links: Option<Arc<Feed<MakerPages>>>,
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
        .map(|(source, urls, cache)| Arc::new(Feed::new(source, urls, cache)))
        .collect::<Vec<_>>();
        // They go by the sources' ids: no use without one.
        let links = (!feeds.is_empty() && !config.links_urls.is_empty())
            .then(|| Arc::new(Feed::new(MakerPages, config.links_urls, config.links_cache)));
        Ok(Self {
            client,
            feeds,
            links,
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
        if let Some(feed) = self.links.as_ref().filter(|f| f.current().is_none()) {
            let (feed, client) = (feed.clone(), self.client.clone());
            tokio::spawn(async move {
                if let Err(e) = feed.get(client).await {
                    tracing::warn!("the makers' product pages: {e:#}");
                }
            });
        }
    }

    /// A filament's page on its maker's own site, when it's clear which one
    /// it is. Only what's already loaded is looked in, as for a barcode.
    pub async fn maker_page(&self, filament: &Named<'_>) -> Option<MakerPage> {
        let feed = self.links.as_ref()?;
        self.load();
        feed.current()?;
        // Loaded, so this doesn't wait: an old copy is refreshed behind it.
        let links = feed.clone().get(self.client.clone()).await.ok()?;
        let loaded: Vec<Arc<Loaded>> = self.feeds.iter().filter_map(|f| f.current()).collect();
        if loaded.is_empty() {
            return None;
        }
        match self.view(loaded).await {
            Ok(view) => links::page_of(
                &links,
                &view.entries,
                &view.from,
                filament,
                Utc::now().date_naive(),
            ),
            Err(e) => {
                tracing::warn!("filament catalog: {e:#}");
                None
            }
        }
    }

    /// Loads the makers' product pages and waits for them.
    #[cfg(test)]
    async fn load_links(&self) {
        let feed = self.links.clone().expect("product pages");
        feed.get(self.client.clone()).await.unwrap();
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

/// Sizes still sold first, then 1.75 mm before thicker, and the usual 1 kg
/// before others; the same size listed twice keeps its spool weight.
pub(super) fn sort_sizes(sizes: &mut Vec<Size>) {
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

#[cfg(test)]
mod tests {
    use super::{
        names::{key_material, match_key, material_code, product_name},
        ofd::codes_in,
        rollcalldb::parse_rollcalldb,
        spoolmandb::{parse_spoolmandb, spoolman_hex},
        *,
    };
    use std::path::PathBuf;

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
            serde_json::from_str(include_str!("../../tests/fixtures/spoolmandb-keys.json"))
                .unwrap();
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
            serde_json::from_str(include_str!("../../tests/fixtures/match-keys.json")).unwrap();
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
            links_urls: Vec::new(),
            links_cache: dir.join("links.json"),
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
            links_urls: Vec::new(),
            links_cache: dir.join("links.json"),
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
            links_urls: Vec::new(),
            links_cache: dir.join("links.json"),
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
            links_urls: Vec::new(),
            links_cache: dir.join("links.json"),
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
            links_urls: Vec::new(),
            links_cache: dir.join("links.json"),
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
