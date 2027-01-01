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
pub mod label;
pub mod label_text;
pub mod llm;
pub mod local;
pub mod ocr;
pub mod order;
pub mod page_image;
pub mod sites;
pub mod structured;

use crate::{
    config::{LlmConfig, ScraperConfig},
    error::{AppError, AppResult},
    logging::mask,
};
use draft::{Draft, FieldSource};
use scraper::Html;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};
use url::Url;

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ParseResult {
    /// The link that was read; empty for photos of a label.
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
    /// Reads the text on photos of a label.
    ocr: Arc<dyn TextReader>,
}

/// Reads the text on photos of a label: [`ocr::OcrModels`], or a stand-in
/// in tests.
pub trait TextReader: Send + Sync {
    /// The photos' text, line by line; empty when nothing was read.
    fn read<'a>(
        &'a self,
        photos: &'a [label::Checked],
    ) -> futures_util::future::BoxFuture<'a, Result<String, ocr::OcrError>>;
}

impl TextReader for ocr::OcrModels {
    fn read<'a>(
        &'a self,
        photos: &'a [label::Checked],
    ) -> futures_util::future::BoxFuture<'a, Result<String, ocr::OcrError>> {
        Box::pin(self.read_text(photos))
    }
}

/// The model that reads product pages.
pub enum Ai {
    Claude(llm::LlmExtractor),
    Local(local::LocalExtractor),
}

impl Ai {
    /// Reads a page's text. `materials` are the codes on the list, which
    /// the model is asked to answer with where one fits.
    pub async fn extract(
        &self,
        url: &str,
        page_text: &str,
        materials: &[String],
    ) -> anyhow::Result<Draft> {
        match self {
            Ai::Claude(c) => c.extract(url, page_text, materials).await,
            Ai::Local(l) => l.extract(url, page_text, materials).await,
        }
    }

    /// Reads photos of a filament's label or box.
    pub async fn read_label(
        &self,
        photos: &[label::Checked],
        materials: &[String],
    ) -> anyhow::Result<Draft> {
        match self {
            Ai::Claude(c) => c.read_label(photos, materials).await,
            Ai::Local(l) => l.read_label(photos, materials).await,
        }
    }

    /// Fills in a filament's details from the text OCR read off its label
    /// photos.
    pub async fn read_label_text(&self, text: &str, materials: &[String]) -> anyhow::Result<Draft> {
        match self {
            Ai::Claude(c) => c.read_label_text(text, materials).await,
            Ai::Local(l) => l.read_label_text(text, materials).await,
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
    /// The service. `ocr` reads the text on label photos: the
    /// [`ocr::OcrModels`] from the config, or a stand-in in tests.
    pub fn new(
        cfg: &ScraperConfig,
        llm: Option<LlmConfig>,
        ocr: Arc<dyn TextReader>,
    ) -> anyhow::Result<Self> {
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
            ocr,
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

    /// Reads a product page into a draft. `materials` are the codes on the
    /// list: a material the page names is one of them when it can be.
    pub async fn parse(&self, raw_url: &str, materials: &[String]) -> AppResult<ParseResult> {
        let url = Url::parse(raw_url.trim())
            .map_err(|_| AppError::BadRequest("that doesn't look like a valid URL".into()))?;
        let target = fetch::validate_target(&url, self.cfg.allows_private_hosts())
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
        let mut color_gone = false;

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
                tracing::debug!(
                    "link parser: {} answered {} with {} bytes{}{}; found {}",
                    mask::url(page.final_url.as_str()),
                    page.status.as_u16(),
                    page.body.len(),
                    if blocked { ", blocked" } else { "" },
                    if extracted.shopify {
                        ", a Shopify shop"
                    } else {
                        ""
                    },
                    layer_names(&extracted.layers)
                );
                for (src, layer) in &extracted.layers {
                    tracing::trace!(
                        "link parser: {src:?} gave {}",
                        serde_json::to_value(layer)
                            .map(|v| mask::json(&v))
                            .unwrap_or_default()
                    );
                }
                if blocked {
                    warnings.push(
                        "The site blocked automated access, so only details from the link itself \
                         were filled in. Please fill in the rest."
                            .into(),
                    );
                } else if !page.status.is_success() {
                    warnings.push(format!("The page returned HTTP {}.", page.status.as_u16()));
                }
                if extracted.shopify
                    && let Some((layer, gone)) = self.shopify_layer(&page.final_url).await
                {
                    html_layers.push((FieldSource::ShopifyJson, layer));
                    color_gone = gone;
                }
                if !blocked {
                    html_layers.append(&mut extracted.layers);
                    page_text = extracted.page_text;
                }
            }
            Err(e) => {
                tracing::debug!(
                    "link parser: couldn't download {}: {}",
                    mask::url(url.as_str()),
                    mask::text(&e)
                );
                warnings.push(format!(
                    "Couldn't download the page ({e}), so only details from the link were filled in."
                ))
            }
        }

        // The rest of the page describes the color the shop shows instead.
        if color_gone {
            for (_, layer) in &mut html_layers {
                layer.color_name = None;
                layer.color_hex = None;
            }
            warnings.push(
                "The shop no longer has the color this link was for. Fill in the color yourself."
                    .into(),
            );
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

        if let Some(llm) = self.ai()
            && !draft.has_essentials()
            && !page_text.trim().is_empty()
        {
            let text = truncate(&page_text, llm::MAX_PAGE_CHARS);
            tracing::debug!(
                "link parser: the page left out {:?}; asking the AI model",
                draft.missing()
            );
            match llm.extract(final_url.as_str(), text, materials).await {
                Ok(mut layer) => {
                    if color_gone {
                        layer.color_name = None;
                        layer.color_hex = None;
                    }
                    draft.fill_from(layer, FieldSource::Llm, &mut sources)
                }
                Err(e) => {
                    tracing::warn!(error = %e, "LLM extraction failed");
                    warnings.push("The AI-assisted extraction step failed; showing what the page parser found.".into());
                }
            }
        }

        draft.fill_from(url_layer(&final_url), FieldSource::Url, &mut sources);
        if final_url != url {
            draft.fill_from(url_layer(&url), FieldSource::Url, &mut sources);
        }
        finalize(&mut draft, &mut sources, materials);

        let missing = draft.missing();
        let complete = draft.has_essentials();
        tracing::debug!(
            "link parser: {}: fields from {}; missing {missing:?}",
            mask::url(url.as_str()),
            sources
                .iter()
                .map(|(field, src)| format!("{field} ({src:?})"))
                .collect::<Vec<_>>()
                .join(", ")
        );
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

    /// Reads a filament's details from photos of its label or box, for the
    /// same form a product page fills. The text on the photos is read first
    /// (OCR) and turned into fields. With an AI step, the model then fills
    /// what the text left out, from the text; when the text gives none of
    /// brand, material and color, or can't be read at all, the model reads
    /// the photos instead. Without one, whatever the text gave is kept, with
    /// a warning naming what's left. Every field the model fills is marked
    /// as read by the AI, so the form asks to check it. `brands` are the
    /// names the text's brand is looked for among (`Catalog::brands`).
    pub async fn read_label(
        &self,
        photos: Vec<label::Photo>,
        materials: &[String],
        brands: &brands::BrandIndex,
    ) -> AppResult<ParseResult> {
        let photos = label::check(photos)?;
        let ai = self.ai();
        let mut draft = Draft::default();
        let mut sources = BTreeMap::new();
        let mut warnings = Vec::new();
        // Why the text couldn't be read, for the message if the model
        // can't read the photos either.
        let mut ocr_failed = None;
        // The text gave some details but none of brand, material and
        // color, and there's no model to ask for them.
        let mut partial = false;
        let text = match self.ocr.read(&photos).await {
            Ok(text) => Some(text),
            Err(e) if ai.is_some() => {
                tracing::warn!(error = %e, "reading a label's text failed; the AI model reads the photos");
                ocr_failed = Some(e);
                None
            }
            Err(e) => {
                tracing::warn!(error = %e, "reading a label's text failed");
                return Err(match e {
                    // The photo is the sender's to fix.
                    ocr::OcrError::Photo(_) => AppError::BadRequest(e.to_string()),
                    _ => AppError::Unavailable(e.to_string()),
                });
            }
        };
        let read_text = text.map(|text| {
            let (found, lot_number) = label_text::parse(&text, brands);
            (text, found, lot_number)
        });
        match (read_text, ai) {
            // The text gave something to go on.
            (Some((text, found, lot_number)), ai)
                if found.brand_name.is_some()
                    || found.material_code.is_some()
                    || found.color_name.is_some() =>
            {
                draft.fill_from(found, FieldSource::Ocr, &mut sources);
                if let Some(lot) = lot_number {
                    draft.lot_number = Some(lot);
                    sources.insert("lot_number".into(), FieldSource::Ocr);
                }
                // What can't be right is dropped first, so the model is
                // asked for it too.
                normalize(&mut draft, materials);
                if let Some(ai) = ai.filter(|_| !draft.has_essentials()) {
                    match ai.read_label_text(&text, materials).await {
                        Ok(filled) => {
                            let lot_number = filled.lot_number.clone();
                            draft.fill_from(filled, FieldSource::Llm, &mut sources);
                            if draft.lot_number.is_none() && lot_number.is_some() {
                                draft.lot_number = lot_number;
                                sources.insert("lot_number".into(), FieldSource::Llm);
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %format!("{e:#}"), "filling in a label's text failed");
                            warnings.push(if crate::net::is_hosted_refusal(e.as_ref()) {
                                // The model wasn't asked: its address was refused.
                                crate::net::HOSTED_ONLY.into()
                            } else {
                                format!("The AI model couldn't fill in the rest: {e:#}")
                            });
                        }
                    }
                }
            }
            // No text, or none of it useful: the model reads the photos.
            (_, Some(ai)) => {
                let read = ai.read_label(&photos, materials).await.map_err(|e| {
                    tracing::warn!(error = %format!("{e:#}"), "reading a label failed");
                    // The model wasn't asked: a hosted Rollcall refused its
                    // address, and says only that.
                    if crate::net::is_hosted_refusal(e.as_ref()) {
                        return AppError::Unavailable(crate::net::HOSTED_ONLY.into());
                    }
                    let mut msg = match &*ai {
                        Ai::Claude(_) => format!("Claude couldn't read the photos: {e:#}"),
                        Ai::Local(_) => format!(
                            "The AI model couldn't read the photos: {e:#}. Reading labels needs a \
                             model that takes pictures, such as qwen2.5vl, llama3.2-vision or gemma3."
                        ),
                    };
                    if let Some(ocr) = &ocr_failed {
                        msg.push_str(&format!(" (Built-in reading also failed: {ocr})"));
                    }
                    AppError::Unavailable(msg)
                })?;
                let lot_number = read.lot_number.clone();
                draft.fill_from(read, FieldSource::Llm, &mut sources);
                draft.lot_number = lot_number;
                if draft.lot_number.is_some() {
                    sources.insert("lot_number".into(), FieldSource::Llm);
                }
            }
            // No model to ask: whatever the text gave (temperatures, a lot
            // number) fills the form, and the warning below says what's
            // left. Text that gave nothing leaves `sources` empty.
            (Some((_, found, lot_number)), None) => {
                draft.fill_from(found, FieldSource::Ocr, &mut sources);
                if let Some(lot) = lot_number {
                    draft.lot_number = Some(lot);
                    sources.insert("lot_number".into(), FieldSource::Ocr);
                }
                partial = true;
            }
            // Unreachable: without a model, a failed reading returned above.
            (None, None) => {}
        }
        finalize(&mut draft, &mut sources, materials);
        // A label has no picture link, price or store.
        let missing: Vec<_> = draft
            .missing()
            .into_iter()
            .filter(|f| !matches!(*f, "title" | "image_url" | "price" | "currency"))
            .collect();
        let complete = draft.has_essentials();
        if sources.is_empty() {
            warnings.push(
                "Nothing could be read from the photos. Try a closer, sharper photo of the label."
                    .into(),
            );
        } else if partial {
            warnings.push(
                "The brand, material and color couldn't be read from the label. \
                 Fill them in, and check the other highlighted fields."
                    .into(),
            );
        } else if !complete {
            warnings
                .push("Some details weren't on the label. Check the highlighted fields.".into());
        }
        Ok(ParseResult {
            url: String::new(),
            final_url: None,
            fetched: false,
            blocked: false,
            complete,
            draft,
            sources,
            missing,
            warnings,
        })
    }

    /// What the shop's product data gives, and whether the link's color is
    /// gone from it.
    async fn shopify_layer(&self, page_url: &Url) -> Option<(Draft, bool)> {
        let json_url = sites::shopify::json_url(page_url)?;
        let resp = fetch::get(&self.client, &json_url, self.cfg.max_body_bytes)
            .await
            .ok()?;
        if !resp.status.is_success() {
            return None;
        }
        let product: sites::shopify::Product = serde_json::from_str(&resp.body).ok()?;
        let sites::shopify::Extracted {
            draft: mut d,
            text,
            color_gone,
        } = sites::shopify::extract(&product, page_url);
        let specs = heuristics::extract(&text);
        d.fill_from(specs, FieldSource::ShopifyJson, &mut BTreeMap::new());
        Some((d, color_gone))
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
    finalize(&mut d, &mut src, &[]);
    (d, src)
}

/// The kinds of data a page held, in the order they're used, for the log.
fn layer_names(layers: &[(FieldSource, Draft)]) -> String {
    if layers.is_empty() {
        return "nothing structured".into();
    }
    layers
        .iter()
        .map(|(s, _)| format!("{s:?}"))
        .collect::<Vec<_>>()
        .join(", ")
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
    // On a marketplace, the product's words often start with the brand.
    let brand = url.host_str().and_then(brands::from_host).or_else(|| {
        url.path_segments()?
            .find_map(|segment| brands::at_start(&segment.replace(['-', '_', '+'], " ")))
    });
    Draft {
        brand_name: brand.map(String::from),
        material_code: heuristics::detect_material(&titled).map(String::from),
        color_name: colors::find_in_title(&titled),
        // A link writes 1.75mm as "1-75mm".
        diameter_mm: heuristics::detect_diameter(
            &titled.replace("1 75", "1.75").replace("2 85", "2.85"),
        ),
        ..Default::default()
    }
}

/// Normalization and derived fields after all extractors ran. `materials`
/// are the codes on the list.
fn finalize(d: &mut Draft, sources: &mut BTreeMap<String, FieldSource>, materials: &[String]) {
    normalize(d, materials);
    // Several colors ("Red+Yellow+Blue") have no one swatch to derive.
    if d.color_hex.is_none()
        && let Some(hex) = d
            .color_name
            .as_deref()
            .filter(|c| !c.contains('+'))
            .and_then(colors::hex_for)
    {
        d.color_hex = crate::models::normalize_hex(hex);
        sources.insert("color_hex".into(), FieldSource::Derived);
    }
    // A short title makes a good product name once the brand is removed;
    // long marketplace titles are left for the user to shorten.
    if d.product_name.is_none()
        && let Some(title) = d.title.as_deref().filter(|t| t.len() <= 60)
    {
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
        // "Filament Refill 1.75mm,1kg,Oak": the size and color have fields of
        // their own.
        let sizeless = heuristics::without_sizes(name);
        let name = if sizeless == name {
            sizeless
        } else {
            sizeless
                .split(", ")
                .filter(|part| {
                    d.color_name
                        .as_deref()
                        .is_none_or(|color| !part.eq_ignore_ascii_case(color))
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        if !name.is_empty() {
            d.product_name = Some(name);
            sources.insert("product_name".into(), FieldSource::Derived);
        }
    }
    // The finish the names give away ("Silk Gold"), for the person to check.
    d.finish = crate::models::Finish::guess(
        d.material_code.as_deref().unwrap_or_default(),
        &[
            d.title.as_deref(),
            d.product_name.as_deref(),
            d.color_name.as_deref(),
        ],
    );
    if d.finish.is_some() {
        sources.insert("finish".into(), FieldSource::Derived);
    }
    // A value dropped above (a nozzle at 100 °C, a blank brand) has no
    // source: the form would ask to check an empty field.
    let missing = d.missing();
    sources.retain(|field, _| {
        !missing.contains(&field.as_str())
            && match field.as_str() {
                "lot_number" => d.lot_number.is_some(),
                "finish" => d.finish.is_some(),
                _ => true,
            }
    });
}

/// The part of [`finalize`] that only cleans up the values there: it drops
/// what can't be right (a nozzle at 100 °C, a blank brand, a material that
/// isn't one) and fills nothing. Doing it twice changes nothing, so it can
/// run before deciding what is still missing.
fn normalize(d: &mut Draft, materials: &[String]) {
    d.sanitize();
    if let Some(b) = d.brand_name.take() {
        let b = brands::canonicalize(&b);
        d.brand_name = (!b.is_empty()).then_some(b);
    }
    // A code on the list stays. Structured sources sometimes give
    // "Polylactic Acid (PLA)", which is read for the material it means, and
    // a short code the list doesn't have ("PEKK") is kept, to be added to
    // the list when the spool is saved.
    if let Some(code) = d.material_code.take() {
        d.material_code = crate::materials::normalize_code(&code)
            .filter(|c| materials.contains(c))
            .or_else(|| crate::materials::from_text(&code));
    }
    // Shops sell sizes as colors: "1000g Oak".
    if let Some(color) = d.color_name.take() {
        let color = heuristics::without_sizes(&color);
        d.color_name = (!color.is_empty()).then_some(color);
    }
    if let Some(hex) = d.color_hex.take() {
        d.color_hex = crate::models::normalize_hex(&hex);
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

    /// A listing that names the printers it suits, with the size in its
    /// color and title.
    const REFILL: &str = "https://www.amazon.com/SUNLU-Filament-1-75mm-Suitable-Dimensional-dp-B0H5Q97JKG/dp/B0H5Q97JKG?th=1";

    #[test]
    fn a_blocked_marketplace_link_still_gives_its_brand_and_diameter() {
        let d = url_layer(&Url::parse(REFILL).unwrap());
        assert_eq!(d.brand_name.as_deref(), Some("SUNLU"));
        assert_eq!(d.diameter_mm, Some(rust_decimal::Decimal::new(175, 2)));
        // A brand further on is one it works with, or something else.
        let d = url_layer(
            &Url::parse("https://www.amazon.com/PLA-Refill-for-Bambu-Lab/dp/B000TEST").unwrap(),
        );
        assert_eq!(d.brand_name, None);
    }

    #[test]
    fn sizes_are_no_part_of_a_color_or_product_name() {
        let page = |title: &str| {
            format!(
                r#"<span id="productTitle">{title}</span>
                <div id="productOverview_feature_div"><table>
                <tr><td>Color</td><td>1000g Oak</td></tr></table></div>
                <div id="feature-bullets"><ul><li>SUNLU PETG Refill</li></ul></div>"#
            )
        };
        let (d, _) = run(REFILL, &page("SUNLU Filament Refill 1.75mm,1kg,Oak"));
        assert_eq!(d.color_name.as_deref(), Some("Oak"));
        assert_eq!(d.product_name.as_deref(), Some("Filament Refill"));
        assert_eq!(d.material_code.as_deref(), Some("PETG"));
        assert_eq!(d.nominal_weight_g, Some(rust_decimal::Decimal::from(1000)));

        // No brand line: the title's first brand is the maker.
        let (d, _) = run(
            REFILL,
            &page("SUNLU Filament Refill 1.75mm,1kg,Oak | Suitable for Bambu Lab Filament"),
        );
        assert_eq!(d.brand_name.as_deref(), Some("SUNLU"));
    }

    /// A material and a finish, as the extractors might have left them.
    /// A filament of several colors has no one swatch to derive.
    #[test]
    fn several_colors_derive_no_swatch() {
        let mut d = Draft {
            color_name: Some("Red+Yellow+Blue".into()),
            ..Default::default()
        };
        let mut src = BTreeMap::new();
        finalize(&mut d, &mut src, &[]);
        assert_eq!(d.color_hex, None);
        assert!(!src.contains_key("color_hex"));
        let mut d = Draft {
            color_name: Some("Red".into()),
            ..Default::default()
        };
        finalize(&mut d, &mut src, &[]);
        assert_eq!(d.color_hex.as_deref(), Some("#D32F2F"));
    }

    fn finalized(material: &str, title: &str, known: &[&str]) -> Draft {
        let mut d = Draft {
            material_code: Some(material.into()),
            title: Some(title.into()),
            ..Default::default()
        };
        let known: Vec<String> = known.iter().map(|c| c.to_string()).collect();
        finalize(&mut d, &mut BTreeMap::new(), &known);
        d
    }

    #[test]
    fn materials_are_read_against_the_list() {
        for (text, known, code) in [
            // A code on the list stays, however it's written.
            ("pctg", &["PLA", "PCTG"][..], Some("PCTG")),
            ("My Blend", &["MY-BLEND"], Some("MY-BLEND")),
            // Words are read for the material they mean.
            ("Polylactic Acid (PLA)", &["PLA"], Some("PLA")),
            ("Silk PLA", &[], Some("PLA-SILK")),
            // A short code the list doesn't have is kept, to be added.
            ("PEKK", &["PLA"], Some("PEKK")),
            ("PA6-CF", &[], Some("PA6-CF")),
            // Nothing a material could be.
            ("High quality 3D printing filament", &["PLA"], None),
        ] {
            let d = finalized(text, "A spool", known);
            assert_eq!(d.material_code.as_deref(), code, "{text:?}");
        }
    }

    #[test]
    fn a_dropped_value_has_no_source() {
        let mut d = Draft {
            brand_name: Some("  ".into()),
            nozzle_temp_min_c: Some(100),
            nozzle_temp_max_c: Some(120),
            bed_temp_min_c: Some(60),
            lot_number: Some(" ".into()),
            ..Default::default()
        };
        let mut sources: BTreeMap<String, FieldSource> = [
            "brand_name",
            "nozzle_temp_min_c",
            "nozzle_temp_max_c",
            "bed_temp_min_c",
            "lot_number",
        ]
        .into_iter()
        .map(|f| (f.to_string(), FieldSource::Ocr))
        .collect();
        finalize(&mut d, &mut sources, &[]);
        assert_eq!(
            sources.keys().collect::<Vec<_>>(),
            ["bed_temp_min_c"],
            "{d:?}"
        );
    }

    #[test]
    fn the_finish_comes_from_the_names() {
        use crate::models::Finish;
        let d = finalized("PLA", "eSUN Silk PLA Gold 1kg", &[]);
        assert_eq!(d.finish, Some(Finish::Silk));
        let d = finalized("PETG-CF", "Bambu PETG-CF Black", &[]);
        assert_eq!(d.finish, Some(Finish::Carbon));
        let mut sources = BTreeMap::new();
        let mut d = Draft {
            color_name: Some("Galaxy Black".into()),
            ..Default::default()
        };
        finalize(&mut d, &mut sources, &[]);
        assert_eq!(d.finish, Some(Finish::Sparkle));
        assert_eq!(sources.get("finish"), Some(&FieldSource::Derived));
        // Nothing says, so nothing is guessed, and it isn't "missing".
        let d = finalized("PLA", "HATCHBOX PLA Black", &[]);
        assert_eq!(d.finish, None);
        assert!(!d.missing().contains(&"finish"));
    }

    /// The page of a color that's gone shows, and describes, another one.
    #[tokio::test]
    async fn a_link_to_a_color_that_is_gone_gets_no_color() {
        let page = r#"<html><head><title>Acme PLA</title>
<script src="https://cdn.shopify.com/a.js"></script>
<script type="application/ld+json">{"@type": "Product", "name": "Acme PLA", "color": "Black"}</script>
</head><body><table><tr><td>Color</td><td>Black</td></tr></table></body></html>"#;
        let product = serde_json::json!({
            "title": "Acme PLA", "vendor": "Acme", "options": [{ "name": "Filament Color" }],
            "variants": [
                { "id": 1, "title": "Black", "price": 1999, "option1": "Black" },
                { "id": 2, "title": "White", "price": 1999, "option1": "White" }
            ]
        });
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri| async move {
            if uri.path().ends_with(".js") {
                product.to_string()
            } else {
                page.to_string()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let cfg = crate::config::ScraperConfig {
            allow_private_hosts: true,
            ..Default::default()
        };
        let scraper = ScraperService::new(
            &cfg,
            None,
            Arc::new(ocr::OcrModels::new(
                Default::default(),
                reqwest::Client::new(),
            )),
        )
        .unwrap();
        let read = async |variant: u8| {
            let url = format!("http://127.0.0.1:{port}/products/pla?variant={variant}");
            scraper.parse(&url, &[]).await.unwrap()
        };
        let there = read(2).await;
        assert_eq!(there.draft.color_name.as_deref(), Some("White"));
        let gone = read(3).await;
        assert_eq!((gone.draft.color_name, gone.draft.color_hex), (None, None));
        assert!(gone.missing.contains(&"color_name"));
        assert!(
            gone.warnings
                .iter()
                .any(|w| w.contains("no longer has the color")),
            "{:?}",
            gone.warnings
        );
    }
}
