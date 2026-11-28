//! Product page metadata extraction for `POST /api/filaments/parse-url`.
//!
//! The pipeline runs extractors from most to least trustworthy and fills each
//! field from the first one that finds it:
//!
//! 1. Shopify product JSON (stores that expose `/products/<handle>.js`)
//! 2. schema.org JSON-LD `Product`
//! 3. Site adapters (Amazon)
//! 4. Generic spec tables / definition lists / "Key: Value" bullets
//! 5. OpenGraph and meta tags
//! 6. Regex over the product title
//! 7. Regex over visible page text
//! 8. Optional AI pass, Claude or a local model (only if one is chosen and
//!    essentials are still missing)
//! 9. URL and domain hints
//! 10. Derived values (swatch hex from the color name)
//!
//! It never fails because data is missing: the caller gets whatever was found,
//! the list of missing fields, and human-readable warnings.

pub mod brands;
pub mod colors;
pub mod draft;
pub mod fetch;
pub mod heuristics;
pub mod llm;
pub mod local;
pub mod sites;
pub mod structured;

use crate::{
    config::{LlmConfig, ScraperConfig},
    error::{AppError, AppResult},
};
use draft::{Draft, FieldSource};
use scraper::Html;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};
use url::Url;

const MATERIAL_CODES: &[&str] = &[
    "PLA",
    "PLA+",
    "PLA-SILK",
    "PLA-MATTE",
    "PLA-CF",
    "PETG",
    "PETG-CF",
    "ABS",
    "ASA",
    "TPU",
    "PA",
    "PA-CF",
    "PC",
    "HIPS",
    "PVA",
];

#[derive(Debug, Serialize)]
pub struct ParseResult {
    pub url: String,
    pub final_url: Option<String>,
    /// The page was downloaded (even if it turned out to be a bot wall).
    pub fetched: bool,
    /// The site served a captcha / access-denied page.
    pub blocked: bool,
    /// True when brand, material, color and nozzle/bed temps were all found.
    pub complete: bool,
    pub draft: Draft,
    /// Which extractor supplied each field.
    pub sources: BTreeMap<String, FieldSource>,
    pub missing: Vec<&'static str>,
    pub warnings: Vec<String>,
}

pub struct ScraperService {
    client: reqwest::Client,
    cfg: ScraperConfig,
    /// The AI step the admin chose, if any.
    ai: RwLock<Option<Arc<Ai>>>,
    /// Claude from `ANTHROPIC_API_KEY`, used unless the admin chose otherwise.
    env_llm: Option<LlmConfig>,
}

/// The model that reads pages and photos.
pub enum Ai {
    Claude(llm::LlmExtractor),
    Local(local::LocalExtractor),
}

impl Ai {
    pub async fn extract(&self, url: &str, page_text: &str) -> anyhow::Result<Draft> {
        match self {
            Ai::Claude(c) => c.extract(url, page_text).await,
            Ai::Local(l) => l.extract(url, page_text).await,
        }
    }

    pub async fn extract_image(&self, media_type: &str, image: &[u8]) -> anyhow::Result<Draft> {
        match self {
            Ai::Claude(c) => c.extract_image(media_type, image).await,
            Ai::Local(l) => l.extract_image(media_type, image).await,
        }
    }
}

/// Which AI step to use, as the admin set it in Settings.
#[derive(Debug, Clone)]
pub enum AiChoice {
    /// Nothing chosen: Claude if `ANTHROPIC_API_KEY` is set, else none.
    Environment,
    None,
    /// Claude, with this key (or else `ANTHROPIC_API_KEY`) and model.
    Claude {
        api_key: Option<String>,
        model: Option<String>,
    },
    Local(local::LocalConfig),
}

/// Claude's model when none is given.
pub const DEFAULT_CLAUDE_MODEL: &str = "claude-opus-5-5";

/// Everything pulled from the HTML in one synchronous pass (`Html` is not `Send`).
struct HtmlLayers {
    layers: Vec<(FieldSource, Draft)>,
    page_text: String,
    blocked: bool,
    shopify: bool,
}

impl ScraperService {
    pub fn new(cfg: &ScraperConfig, llm: Option<LlmConfig>) -> anyhow::Result<Self> {
        Ok(Self {
            client: fetch::build_client(cfg)?,
            cfg: cfg.clone(),
            ai: RwLock::new(
                llm.clone()
                    .map(llm::LlmExtractor::new)
                    .transpose()?
                    .map(|c| Arc::new(Ai::Claude(c))),
            ),
            env_llm: llm,
        })
    }

    /// Switches the AI step to `choice`.
    pub fn set_ai(&self, choice: &AiChoice) -> anyhow::Result<()> {
        let ai = match choice {
            AiChoice::None => None,
            AiChoice::Environment => self
                .env_llm
                .clone()
                .map(|c| Ok::<_, anyhow::Error>(Ai::Claude(llm::LlmExtractor::new(c)?)))
                .transpose()?,
            AiChoice::Claude { api_key, model } => {
                let env = self.env_llm.clone();
                let Some(api_key) = api_key
                    .clone()
                    .filter(|k| !k.is_empty())
                    .or_else(|| env.as_ref().map(|e| e.api_key.clone()))
                else {
                    anyhow::bail!("Claude needs an API key");
                };
                let model = model
                    .clone()
                    .filter(|m| !m.is_empty())
                    .or_else(|| env.as_ref().map(|e| e.model.clone()))
                    .unwrap_or_else(|| DEFAULT_CLAUDE_MODEL.into());
                let base_url = env
                    .map(|e| e.base_url)
                    .unwrap_or_else(|| "https://api.anthropic.com".into());
                Some(Ai::Claude(llm::LlmExtractor::new(LlmConfig {
                    api_key,
                    model,
                    base_url,
                })?))
            }
            AiChoice::Local(cfg) => Some(Ai::Local(local::LocalExtractor::new(cfg.clone())?)),
        };
        *self.ai.write().expect("ai lock") = ai.map(Arc::new);
        Ok(())
    }

    /// The AI step now, if there is one.
    pub fn ai(&self) -> Option<Arc<Ai>> {
        self.ai.read().expect("ai lock").clone()
    }

    /// Whether `ANTHROPIC_API_KEY` is set, so Claude works without a key in Settings.
    pub fn env_has_claude(&self) -> bool {
        self.env_llm.is_some()
    }

    pub async fn parse(&self, raw_url: &str) -> AppResult<ParseResult> {
        let url = Url::parse(raw_url.trim())
            .map_err(|_| AppError::BadRequest("that doesn't look like a valid URL".into()))?;
        let target = fetch::validate_target(&url, self.cfg.allow_private_hosts)
            .await
            .map_err(|e| AppError::BadRequest(e.to_string()))?;

        let mut warnings = Vec::new();
        let mut draft = Draft::default();
        let mut sources = BTreeMap::new();
        let mut final_url = url.clone();
        let mut fetched = false;
        let mut blocked = false;
        let mut page_text = String::new();
        let mut html_layers = Vec::new();

        let download = match target {
            fetch::Target::Ok => fetch::get(&self.client, &url, self.cfg.max_body_bytes)
                .await
                .map_err(|e| e.to_string()),
            fetch::Target::Unresolvable(e) => Err(e),
        };
        match download {
            Ok(page) => {
                fetched = true;
                final_url = page.final_url.clone();
                let mut extracted = extract_html(&page.final_url, &page.body);
                blocked = extracted.blocked || fetch::looks_blocked(page.status, &page.body);
                if blocked {
                    warnings.push(
                        "The site blocked automated access, so only details from the link itself \
                         were filled in. Please fill in the rest."
                            .into(),
                    );
                } else if !page.status.is_success() {
                    warnings.push(format!("The page returned HTTP {}.", page.status.as_u16()));
                }
                if extracted.shopify {
                    if let Some(layer) = self.shopify_layer(&page.final_url).await {
                        html_layers.push(layer);
                    }
                }
                if !blocked {
                    html_layers.append(&mut extracted.layers);
                    page_text = extracted.page_text;
                }
            }
            Err(e) => warnings.push(format!(
                "Couldn't download the page ({e}), so only details from the link were filled in."
            )),
        }

        // Structured layers first, then the title-based pass on whatever title we have.
        let (before_title, after_title): (Vec<_>, Vec<_>) = html_layers
            .into_iter()
            .partition(|(s, _)| *s < FieldSource::Title);
        for (src, layer) in before_title {
            draft.fill_from(layer, src, &mut sources);
        }
        if let Some(title) = draft.title.clone() {
            draft.fill_from(title_layer(&title), FieldSource::Title, &mut sources);
        }
        for (src, layer) in after_title {
            draft.fill_from(layer, src, &mut sources);
        }

        if let Some(llm) = self.ai() {
            if !draft.has_essentials() && !page_text.trim().is_empty() {
                let text = truncate(&page_text, llm::MAX_PAGE_CHARS);
                match llm.extract(final_url.as_str(), text).await {
                    Ok(layer) => draft.fill_from(layer, FieldSource::Llm, &mut sources),
                    Err(e) => {
                        tracing::warn!(error = %e, "LLM extraction failed");
                        warnings.push("The AI-assisted extraction step failed; showing what the page parser found.".into());
                    }
                }
            }
        }

        draft.fill_from(url_layer(&final_url), FieldSource::Url, &mut sources);
        if final_url != url {
            draft.fill_from(url_layer(&url), FieldSource::Url, &mut sources);
        }
        finalize(&mut draft, &mut sources);

        let missing = draft.missing();
        let complete = draft.has_essentials();
        if !complete && !blocked && fetched {
            warnings.push("Some details weren't on the page. Check the highlighted fields.".into());
        }
        Ok(ParseResult {
            url: url.to_string(),
            final_url: fetched.then(|| final_url.to_string()),
            fetched,
            blocked,
            complete,
            draft,
            sources,
            missing,
            warnings,
        })
    }

    /// Whether label photos are read here (there's an AI step).
    pub fn reads_photos(&self) -> bool {
        self.ai().is_some()
    }

    /// Whether barcodes the catalog doesn't know are looked up online.
    pub fn looks_up_barcodes(&self) -> bool {
        self.cfg.barcode_lookup.is_some()
    }

    /// Reads a photo of a spool or box label with the AI step.
    pub async fn parse_photo(&self, media_type: &str, image: &[u8]) -> AppResult<ParseResult> {
        let Some(llm) = self.ai() else {
            return Err(AppError::NotFound("label photo reading"));
        };
        let layer = llm.extract_image(media_type, image).await.map_err(|e| {
            tracing::warn!(error = %e, "reading a label photo failed");
            AppError::Unavailable(
                "The photo couldn't be read right now. Try again, or enter the details yourself."
                    .into(),
            )
        })?;
        let mut draft = Draft::default();
        let mut sources = BTreeMap::new();
        draft.fill_from(layer, FieldSource::Llm, &mut sources);
        if let Some(title) = draft.title.clone() {
            draft.fill_from(title_layer(&title), FieldSource::Title, &mut sources);
        }
        Ok(label_result(draft, sources))
    }

    /// Looks a barcode up online, if that's turned on. `None` when it's off
    /// or the lookup doesn't know the code; an error when it can't be reached.
    pub async fn lookup_barcode(&self, code: &str) -> anyhow::Result<Option<ParseResult>> {
        let Some(template) = &self.cfg.barcode_lookup else {
            return Ok(None);
        };
        let url = template.replace("{code}", code);
        let res = self
            .client
            .get(&url)
            .header("accept", "application/json")
            .send()
            .await?;
        // UPCitemdb answers 404 for a code it doesn't know, and 429 once the
        // day's lookups are used up.
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if res.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("the barcode lookup's daily limit is used up");
        }
        let body: UpcLookup = res.error_for_status()?.json().await?;
        let Some(item) = body
            .items
            .into_iter()
            .find(|i| i.title.as_deref().is_some_and(|t| !t.trim().is_empty()))
        else {
            return Ok(None);
        };
        Ok(Some(lookup_result(item)))
    }

    async fn shopify_layer(&self, page_url: &Url) -> Option<(FieldSource, Draft)> {
        let json_url = sites::shopify::json_url(page_url)?;
        let resp = fetch::get(&self.client, &json_url, self.cfg.max_body_bytes)
            .await
            .ok()?;
        if !resp.status.is_success() {
            return None;
        }
        let product: sites::shopify::Product = serde_json::from_str(&resp.body).ok()?;
        let (mut d, text) = sites::shopify::extract(&product, page_url);
        let specs = heuristics::extract(&text);
        d.fill_from(specs, FieldSource::ShopifyJson, &mut BTreeMap::new());
        Some((FieldSource::ShopifyJson, d))
    }
}

/// A barcode lookup's answer, in UPCitemdb's format.
#[derive(serde::Deserialize)]
struct UpcLookup {
    #[serde(default)]
    items: Vec<UpcItem>,
}

#[derive(serde::Deserialize)]
struct UpcItem {
    title: Option<String>,
    brand: Option<String>,
    description: Option<String>,
    #[serde(default)]
    images: Vec<String>,
}

fn lookup_result(item: UpcItem) -> ParseResult {
    let title = item.title.unwrap_or_default().trim().to_string();
    let mut draft = Draft::default();
    let mut sources = BTreeMap::new();
    draft.fill_from(
        Draft {
            title: Some(title.clone()),
            brand_name: item.brand.filter(|b| !b.trim().is_empty()),
            image_url: item.images.into_iter().find(|u| u.starts_with("https://")),
            ..Default::default()
        },
        FieldSource::MetaTags,
        &mut sources,
    );
    draft.fill_from(title_layer(&title), FieldSource::Title, &mut sources);
    if let Some(text) = item.description {
        let mut d = heuristics::extract(&text);
        // Descriptions mention other materials; trust the title for that.
        d.material_code = None;
        draft.fill_from(d, FieldSource::PageText, &mut sources);
    }
    let mut r = label_result(draft, sources);
    if !r.complete {
        r.warnings = vec![
            "The barcode lookup only knew the product's name. Check the highlighted fields.".into(),
        ];
    }
    r
}

/// What the text on a label says, as read in the browser (OCR). Each line is
/// read on its own as well, since a label is a list of short facts.
pub fn parse_label_text(text: &str) -> ParseResult {
    // Photos often turn the degree sign into a quote mark: "50-60'C".
    static DEGREE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(\d)\s*['’`"¢]\s*C\b"#).expect("degree regex")
    });
    let text = &*DEGREE.replace_all(text, "$1°C");
    let mut draft = Draft::default();
    let mut sources = BTreeMap::new();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut layer = heuristics::extract(text);
    layer.brand_name = lines
        .iter()
        .find_map(|l| brands::find_in_text(l))
        .map(String::from);
    layer.color_name = lines
        .iter()
        .find_map(|l| colors::find_in_title(l))
        .or_else(|| lines.iter().find_map(|l| color_after_material(l)));
    if layer.material_code.is_none() {
        layer.material_code = lines
            .iter()
            .find_map(|l| heuristics::detect_material(l))
            .map(String::from);
    }
    // A label may list a temperature range per speed, one per line, and
    // photos misread a digit now and then: take the widest range of the
    // lines whose numbers make sense.
    let per_line: Vec<Draft> = lines.iter().map(|l| heuristics::extract(l)).collect();
    type Range = (Option<i16>, Option<i16>);
    let widest = |range: &dyn Fn(&Draft) -> Range, ok: std::ops::RangeInclusive<i16>| {
        let found: Vec<(Option<i16>, i16)> = per_line
            .iter()
            .filter_map(|d| {
                let (lo, hi) = range(d);
                let hi = hi.filter(|v| ok.contains(v))?;
                Some((lo.filter(|v| ok.contains(v) && *v <= hi), hi))
            })
            .collect();
        let hi = found.iter().map(|f| f.1).max()?;
        let lo = found.iter().filter_map(|f| f.0).min();
        Some((lo, hi))
    };
    if let Some((lo, hi)) = widest(&|d| (d.nozzle_temp_min_c, d.nozzle_temp_max_c), 150..=350) {
        layer.nozzle_temp_min_c = lo;
        layer.nozzle_temp_max_c = Some(hi);
    }
    if let Some((lo, hi)) = widest(&|d| (d.bed_temp_min_c, d.bed_temp_max_c), 0..=130) {
        layer.bed_temp_min_c = lo;
        layer.bed_temp_max_c = Some(hi);
    }
    draft.fill_from(layer, FieldSource::PageText, &mut sources);
    label_result(draft, sources)
}

/// On a line like "Refill PLA Oak Ø1.75mm", the words after the material
/// are usually the color.
fn color_after_material(line: &str) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words
        .iter()
        .position(|w| heuristics::detect_material(w).is_some())?;
    let color: Vec<&str> = words[at + 1..]
        .iter()
        .take_while(|w| {
            w.len() > 1
                && w.chars().all(|c| c.is_alphabetic())
                && w.chars().next().is_some_and(char::is_uppercase)
                && heuristics::detect_material(w).is_none()
                && !["Filament", "Refill", "Spool", "Matte", "Silk", "Basic"].contains(w)
        })
        .take(3)
        .copied()
        .collect();
    (!color.is_empty()).then(|| color.join(" "))
}

/// Codes printed on a label that the catalog may know: a maker's filament
/// or article code after its label, and barcode numbers.
pub fn label_codes(text: &str) -> Vec<crate::catalog::BoxCode> {
    use crate::catalog::{BoxCode, normalize_code};
    use regex::Regex;
    use std::sync::LazyLock;
    static LABELLED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:filament\s*code|article\s*(?:no\.?|number|code)?|art\.?\s*no\.?|item\s*(?:no\.?|number|code)|product\s*code|sku)\W{0,4}([A-Z0-9][A-Z0-9._/-]{2,40})",
        )
        .expect("label code regex")
    });
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b\d{12,13}\b").expect("barcode number regex"));
    let mut out: Vec<BoxCode> = Vec::new();
    let found = LABELLED
        .captures_iter(text)
        .filter_map(|c| normalize_code(&c[1]))
        .chain(
            NUMBER
                .find_iter(text)
                .filter_map(|m| normalize_code(m.as_str()))
                .filter(|c| matches!(c, BoxCode::Gtin(_))),
        );
    for code in found {
        if !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// The result for a label or barcode, which has no page of its own.
fn label_result(mut draft: Draft, mut sources: BTreeMap<String, FieldSource>) -> ParseResult {
    finalize(&mut draft, &mut sources);
    let missing = draft.missing();
    let complete = draft.has_essentials();
    let mut warnings = Vec::new();
    if !complete {
        warnings.push("Some details weren't found. Check the highlighted fields.".into());
    }
    ParseResult {
        url: String::new(),
        final_url: None,
        fetched: false,
        blocked: false,
        complete,
        draft,
        sources,
        missing,
        warnings,
    }
}

/// Runs every HTML-based extractor. Pure and synchronous, so it is easy to
/// test against saved fixture pages.
fn extract_html(url: &Url, body: &str) -> HtmlLayers {
    let doc = Html::parse_document(body);
    let host = url.host_str().unwrap_or_default();
    let mut layers = Vec::new();
    let mut scratch = BTreeMap::new();
    let mut blocked = false;

    let (mut ld, ld_text) = structured::json_ld(&doc);
    ld.fill_from(
        heuristics::extract(&ld_text),
        FieldSource::JsonLd,
        &mut scratch,
    );
    layers.push((FieldSource::JsonLd, ld));

    if sites::amazon::matches_host(host) {
        blocked = sites::amazon::is_blocked(&doc);
        let (mut d, text) = sites::amazon::extract(&doc);
        d.fill_from(
            heuristics::extract(&text),
            FieldSource::SiteAdapter,
            &mut scratch,
        );
        layers.push((FieldSource::SiteAdapter, d));
    }

    let pairs = sites::spec_table::pairs(&doc);
    let (mut table, table_text) = sites::spec_table::extract(&pairs);
    table.fill_from(
        heuristics::extract(&table_text),
        FieldSource::SpecTable,
        &mut scratch,
    );
    layers.push((FieldSource::SpecTable, table));

    layers.push((FieldSource::MetaTags, structured::meta_tags(&doc)));

    let page_text = visible_text(&doc);
    let mut text_layer = heuristics::extract(&page_text);
    // Body text mentions other materials ("also try our PETG"); trust the title for material.
    text_layer.material_code = None;
    text_layer.nominal_weight_g = None;
    layers.push((FieldSource::PageText, text_layer));

    HtmlLayers {
        layers,
        page_text,
        blocked,
        shopify: sites::shopify::looks_like_shopify(body),
    }
}

/// The whole pipeline minus network calls (no Shopify JSON, no LLM). Used by
/// tests and handy for debugging a saved page.
pub fn extract_offline(url: &Url, html: &str) -> (Draft, BTreeMap<String, FieldSource>) {
    let layers = extract_html(url, html);
    let mut d = Draft::default();
    let mut src = BTreeMap::new();
    let (a, b): (Vec<_>, Vec<_>) = layers
        .layers
        .into_iter()
        .partition(|(s, _)| *s < FieldSource::Title);
    for (s, l) in a {
        d.fill_from(l, s, &mut src);
    }
    if let Some(t) = d.title.clone() {
        d.fill_from(title_layer(&t), FieldSource::Title, &mut src);
    }
    for (s, l) in b {
        d.fill_from(l, s, &mut src);
    }
    d.fill_from(url_layer(url), FieldSource::Url, &mut src);
    finalize(&mut d, &mut src);
    (d, src)
}

fn title_layer(title: &str) -> Draft {
    let mut d = heuristics::extract(title);
    d.brand_name = brands::find_in_text(title).map(String::from);
    d.color_name = colors::find_in_title(title);
    d
}

fn url_layer(url: &Url) -> Draft {
    let slug: String = url
        .path_segments()
        .map(|segs| segs.collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
        .replace(['-', '_', '+'], " ");
    let titled: String = slug
        .split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    Draft {
        brand_name: url.host_str().and_then(brands::from_host).map(String::from),
        material_code: heuristics::detect_material(&titled).map(String::from),
        color_name: colors::find_in_title(&titled),
        ..Default::default()
    }
}

/// Normalization and derived fields after all extractors ran.
fn finalize(d: &mut Draft, sources: &mut BTreeMap<String, FieldSource>) {
    d.sanitize();
    if let Some(b) = d.brand_name.take() {
        let b = brands::canonicalize(&b);
        d.brand_name = (!b.is_empty()).then_some(b);
    }
    // Structured sources sometimes give "Polylactic Acid (PLA)"; reduce to a known code.
    if let Some(code) = d.material_code.take() {
        let upper = code.trim().to_ascii_uppercase();
        d.material_code = if MATERIAL_CODES.contains(&upper.as_str()) {
            Some(upper)
        } else {
            heuristics::detect_material(&code).map(String::from)
        };
    }
    if d.color_hex.is_none() {
        if let Some(hex) = d.color_name.as_deref().and_then(colors::hex_for) {
            d.color_hex = Some(hex.to_string());
            sources.insert("color_hex".into(), FieldSource::Derived);
        }
    }
    if let Some(hex) = d.color_hex.take() {
        d.color_hex = crate::models::normalize_hex(&hex);
    }
    // A short title makes a good product name once the brand is removed;
    // long marketplace titles are left for the user to shorten.
    if d.product_name.is_none() {
        if let Some(title) = d.title.as_deref().filter(|t| t.len() <= 60) {
            let name = match d.brand_name.as_deref() {
                Some(b)
                    if title
                        .to_ascii_lowercase()
                        .starts_with(&b.to_ascii_lowercase()) =>
                {
                    title[b.len()..].trim()
                }
                _ => title,
            };
            if !name.is_empty() {
                d.product_name = Some(name.to_string());
                sources.insert("product_name".into(), FieldSource::Derived);
            }
        }
    }
    if let Some(c) = d.currency.take() {
        let c = c.trim().to_ascii_uppercase();
        d.currency = (c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic())).then_some(c);
    }
}

fn visible_text(doc: &Html) -> String {
    const MAX: usize = 300_000;
    let mut out = String::new();
    for node in doc.root_element().descendants() {
        let Some(text) = node.value().as_text() else {
            continue;
        };
        let hidden = node.ancestors().any(|a| {
            a.value().as_element().is_some_and(|e| {
                matches!(
                    e.name(),
                    "script" | "style" | "noscript" | "template" | "svg"
                )
            })
        });
        let t = text.trim();
        if hidden || t.is_empty() {
            continue;
        }
        out.push_str(t);
        out.push('\n');
        if out.len() > MAX {
            break;
        }
    }
    out
}

fn truncate(s: &str, max: usize) -> &str {
    &s[..heuristics::floor_char_boundary(s, s.len().min(max))]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(url: &str, html: &str) -> (Draft, BTreeMap<String, FieldSource>) {
        extract_offline(&Url::parse(url).unwrap(), html)
    }

    #[test]
    fn amazon_fixture_end_to_end() {
        let (d, src) = run(
            "https://www.amazon.com/dp/B000TEST",
            include_str!("../../tests/fixtures/amazon_product.html"),
        );
        assert_eq!(d.brand_name.as_deref(), Some("SUNLU"));
        assert_eq!(d.material_code.as_deref(), Some("PETG"));
        assert_eq!(d.color_name.as_deref(), Some("Black"));
        assert_eq!(d.color_hex.as_deref(), Some("#000000"));
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(230), Some(250))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(70), Some(80)));
        assert_eq!(d.print_speed_max_mm_s, Some(100));
        assert_eq!((d.drying_temp_c, d.drying_time_min), (Some(65), Some(360)));
        assert_eq!(d.diameter_mm, Some(rust_decimal::Decimal::new(175, 2)));
        assert_eq!(d.price, Some(rust_decimal::Decimal::new(1799, 2)));
        assert!(d.has_essentials());
        assert_eq!(src.get("brand_name"), Some(&FieldSource::SiteAdapter));
        assert_eq!(src.get("color_hex"), Some(&FieldSource::Derived));
    }

    #[test]
    fn manufacturer_fixture_end_to_end() {
        let (d, src) = run(
            "https://store.example-filament.com/products/pla-basic",
            include_str!("../../tests/fixtures/manufacturer_jsonld.html"),
        );
        assert_eq!(d.brand_name.as_deref(), Some("Bambu Lab"));
        assert_eq!(d.material_code.as_deref(), Some("PLA"));
        assert_eq!(d.color_name.as_deref(), Some("Jade White"));
        assert_eq!(d.color_hex.as_deref(), Some("#F4F4F0"));
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(190), Some(230))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(35), Some(65)));
        assert_eq!(d.nominal_weight_g, Some(rust_decimal::Decimal::from(1000)));
        assert_eq!(d.product_name.as_deref(), Some("PLA Basic"));
        assert_eq!(src.get("title"), Some(&FieldSource::JsonLd));
    }

    #[test]
    fn blocked_page_falls_back_to_url() {
        let url = Url::parse("https://us.store.bambulab.com/products/petg-hf-black").unwrap();
        let d = url_layer(&url);
        assert_eq!(d.brand_name.as_deref(), Some("Bambu Lab"));
        assert_eq!(d.material_code.as_deref(), Some("PETG"));
        assert_eq!(d.color_name.as_deref(), Some("Black"));
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;
    use crate::catalog::BoxCode;

    /// What Tesseract read off a photo of a refill box's label.
    const REFILL: &str = "mi Oak @1.75mm\nRefill PLA Oak @1.75mm\n03760505A 1kg\n\
        Print Temp: 200-210°C 50 -100mm/s |\n\
        Print Temp: 210-240°C 100-200mm/s Bed temp:50-60'C |\n\
        Spool Temperature Resistance :  <70¢ |\nVIADE IN CHINA\n";

    /// And off a Bambu Lab box, with Chinese read as noise and one
    /// temperature misread.
    const BAMBU: &str = "i £2 (Diameter) FIER] / o£ 0.03 in\n\
        BTENRBE {Printing Temp} FAERIE 70 -230C\n\
        J Bambu PLA 1% (Net Weight) 1kg\n\
        1d Lab Matte FEMS (Filament Code) 11802\n\
        BUEEE (Drying Conditions) 55°C,8H Dark Chocolate\n";

    #[test]
    fn refill_label() {
        let r = parse_label_text(REFILL);
        let d = &r.draft;
        assert_eq!(d.material_code.as_deref(), Some("PLA"));
        assert_eq!(d.color_name.as_deref(), Some("Oak"));
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (Some(200), Some(240))
        );
        assert_eq!((d.bed_temp_min_c, d.bed_temp_max_c), (Some(50), Some(60)));
        assert_eq!(d.diameter_mm, Some(rust_decimal::Decimal::new(175, 2)));
        assert_eq!(d.nominal_weight_g, Some(rust_decimal::Decimal::from(1000)));
    }

    #[test]
    fn bambu_label() {
        let r = parse_label_text(BAMBU);
        let d = &r.draft;
        assert_eq!(d.brand_name.as_deref(), Some("Bambu Lab"));
        assert_eq!(d.color_name.as_deref(), Some("Dark Chocolate"));
        assert_eq!(
            (d.nozzle_temp_min_c, d.nozzle_temp_max_c),
            (None, Some(230)),
            "a misread 70 °C isn't kept"
        );
        assert_eq!((d.drying_temp_c, d.drying_time_min), (Some(55), Some(480)));
        assert_eq!(label_codes(BAMBU), [BoxCode::Other("11802".into())]);
    }

    #[test]
    fn codes_on_labels() {
        assert_eq!(
            label_codes("SKU: A01-N0-1.75-1000-SPLFREE\n6977252427531"),
            [
                BoxCode::Other("A01-N0-1.75-1000-SPLFREE".into()),
                BoxCode::Gtin("6977252427531".into())
            ]
        );
        assert_eq!(label_codes("Print Temp: 200-210°C"), []);
    }
}
