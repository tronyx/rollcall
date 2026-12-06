use super::{Finish, MultiColor, SpecSource};
use chrono::{DateTime, Utc};
use regex::Regex;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use uuid::Uuid;

/// The most colors one filament has.
pub const MAX_COLORS: usize = 8;

/// A filament's colors after the second, as the database keeps them: hex
/// codes with commas between. The first two are `color_hex` and
/// `color_hex_secondary`, where they always were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtraColors(pub Vec<String>);

impl From<Option<String>> for ExtraColors {
    /// Anything that isn't a color is left out rather than refused, so a
    /// row someone edited by hand still loads.
    fn from(stored: Option<String>) -> Self {
        Self(
            stored
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .filter_map(normalize_hex)
                .collect(),
        )
    }
}

impl ExtraColors {
    /// What to store: `None` for no extra colors.
    pub fn stored(&self) -> Option<String> {
        (!self.0.is_empty()).then(|| self.0.join(","))
    }
}

/// Every color of a filament in order: the first, the second and the rest.
pub fn color_list(
    first: Option<&String>,
    second: Option<&String>,
    extra: &ExtraColors,
) -> Vec<String> {
    let Some(first) = first else {
        return Vec::new();
    };
    let mut all = vec![first.clone()];
    if let Some(second) = second {
        all.push(second.clone());
        all.extend(extra.0.iter().cloned());
    }
    all
}

/// Manufacturer-recommended print specs. Shared by the filament row, the
/// create request and the URL parser output so the shapes always match.
#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema,
)]
pub struct FilamentSpecs {
    pub nozzle_temp_min_c: Option<i16>,
    pub nozzle_temp_max_c: Option<i16>,
    pub bed_temp_min_c: Option<i16>,
    pub bed_temp_max_c: Option<i16>,
    pub print_speed_min_mm_s: Option<i16>,
    pub print_speed_max_mm_s: Option<i16>,
    pub drying_temp_c: Option<i16>,
    pub drying_time_min: Option<i32>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub density_g_cm3: Option<Decimal>,
    /// HueForge transmission distance (mm).
    #[sqlx(try_from = "crate::db::OptDec")]
    pub td_value: Option<Decimal>,
}

/// A filament product joined with its brand and material names.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Filament {
    pub id: Uuid,
    pub brand_id: Uuid,
    pub brand_name: String,
    pub material_id: Uuid,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    /// The first color, or the only one.
    pub color_hex: Option<String>,
    /// The second color of a filament with several.
    pub color_hex_secondary: Option<String>,
    /// Every color in order, the two above included. Computed.
    #[sqlx(skip)]
    pub color_hexes: Vec<String>,
    #[serde(skip)]
    #[sqlx(try_from = "Option<String>")]
    pub extra_color_hexes: ExtraColors,
    /// How several colors are carried; `None` when unknown or one color.
    pub multi_color: Option<MultiColor>,
    /// How it looks printed; `None` when unknown.
    pub finish: Option<Finish>,
    #[sqlx(try_from = "crate::db::Dec")]
    pub diameter_mm: Decimal,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub nominal_weight_g: Option<Decimal>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub typical_tare_g: Option<Decimal>,
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub specs: FilamentSpecs,
    pub source_url: Option<String>,
    pub image_url: Option<String>,
    /// Abrasive (needs a hardened nozzle); `None` means as its material is.
    pub is_abrasive: Option<bool>,
    /// Keep at least this many spools: below it, it's time to reorder.
    pub reorder_below: Option<i32>,
    pub spec_source: SpecSource,
    pub scraped_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Filament {
    /// Fills in what is computed after loading.
    pub fn computed(mut self) -> Self {
        self.color_hexes = color_list(
            self.color_hex.as_ref(),
            self.color_hex_secondary.as_ref(),
            &self.extra_color_hexes,
        );
        self
    }
}

/// Inline filament definition used when adding a spool of a product that is
/// not in the catalog yet. Brand and material are matched case-insensitively
/// and created if missing (a material by its code, e.g. "PETG" or "PCTG").
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewFilament {
    pub brand_name: String,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
    pub color_hex_secondary: Option<String>,
    /// Every color in order, up to [`MAX_COLORS`]. When sent it wins over
    /// the two above, which become its first two. Left out, the two above
    /// are the colors (and a filament being changed keeps its further ones
    /// while it still has a second).
    #[serde(default)]
    pub color_hexes: Option<Vec<String>>,
    /// Left out: guessed from the names for a new filament, and kept as it
    /// is for one being changed. Null: unknown.
    #[serde(default, deserialize_with = "present")]
    pub multi_color: Option<Option<MultiColor>>,
    /// Left out: guessed from the names for a new filament, and kept as it
    /// is for one being changed. Null: unknown.
    #[serde(default, deserialize_with = "present")]
    pub finish: Option<Option<Finish>>,
    #[serde(default = "default_diameter")]
    pub diameter_mm: Decimal,
    pub nominal_weight_g: Option<Decimal>,
    pub typical_tare_g: Option<Decimal>,
    #[serde(flatten)]
    pub specs: FilamentSpecs,
    pub source_url: Option<String>,
    pub image_url: Option<String>,
    /// Abrasive (needs a hardened nozzle); leave out to go by the material.
    #[serde(default)]
    pub is_abrasive: Option<bool>,
    #[serde(default)]
    pub spec_source: SpecSource,
    /// Raw parser output, stored for later re-mapping.
    pub scrape_raw: Option<serde_json::Value>,
}

fn default_diameter() -> Decimal {
    Decimal::new(175, 2)
}

/// A field that was sent, even as null, as `Some`.
fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

impl NewFilament {
    /// Normalizes user input before it hits database constraints.
    pub fn normalize(&mut self) {
        // Known brands get one spelling ("bambu lab" → "Bambu Lab").
        self.brand_name = crate::scraper::brands::canonicalize(&self.brand_name);
        // As it is stored ("petg cf" is PETG-CF). What can't be a code is
        // refused when the material is looked up.
        self.material_code = crate::materials::normalize_code(&self.material_code)
            .unwrap_or_else(|| self.material_code.trim().to_ascii_uppercase());
        self.color_name = self.color_name.trim().to_string();
        self.product_name = trim_opt(self.product_name.take());
        self.color_hex = self.color_hex.take().and_then(|h| normalize_hex(&h));
        self.color_hex_secondary = self
            .color_hex_secondary
            .take()
            .and_then(|h| normalize_hex(&h));
        if let Some(list) = self.color_hexes.take() {
            let list: Vec<String> = list.iter().filter_map(|h| normalize_hex(h)).collect();
            self.color_hex = list.first().cloned();
            self.color_hex_secondary = list.get(1).cloned();
            self.color_hexes = Some(list);
        } else if self.color_hex.is_none() {
            // A second color alone is the only color.
            self.color_hex = self.color_hex_secondary.take();
        }
        self.source_url = trim_opt(self.source_url.take());
        self.image_url = trim_opt(self.image_url.take());
    }
}

impl NewFilament {
    /// Refuses a product link that isn't a web address. The page shows it
    /// as a link, so `javascript:` and the like have no business there.
    pub fn check(&self) -> crate::error::AppResult<()> {
        if self
            .color_hexes
            .as_ref()
            .is_some_and(|l| l.len() > MAX_COLORS)
        {
            return Err(crate::error::AppError::BadRequest(format!(
                "a filament has up to {MAX_COLORS} colors"
            )));
        }
        match self.source_url.as_deref() {
            Some(link) if !is_web_link(link) => Err(crate::error::AppError::BadRequest(
                "the product link must be a web address starting with http:// or https://".into(),
            )),
            _ => Ok(()),
        }
    }
}

impl NewFilament {
    /// The colors after the second, once [`Self::normalize`] has run:
    /// the list's when one was sent, else `kept` (a filament being changed
    /// keeps them while it still has two colors).
    pub fn extra_colors(&self, kept: Option<&ExtraColors>) -> ExtraColors {
        match &self.color_hexes {
            Some(list) => ExtraColors(list.iter().skip(2).cloned().collect()),
            None if self.color_hex_secondary.is_some() => kept.cloned().unwrap_or_default(),
            None => ExtraColors::default(),
        }
    }

    /// How many colors it has, with the `extra` ones.
    fn color_count(&self, extra: &ExtraColors) -> usize {
        match (&self.color_hex, &self.color_hex_secondary) {
            (None, _) => 0,
            (Some(_), None) => 1,
            (Some(_), Some(_)) => 2 + extra.0.len(),
        }
    }

    /// The finish to store: what was sent, else `kept` for a filament being
    /// changed, else a guess from the names.
    pub fn finish_or(&self, kept: Option<Option<Finish>>) -> Option<Finish> {
        self.finish.or(kept).unwrap_or_else(|| {
            Finish::guess(
                &self.material_code,
                &[self.product_name.as_deref(), Some(&self.color_name)],
            )
        })
    }

    /// How its colors are carried, the same way; always `None` with fewer
    /// than two colors.
    pub fn multi_color_or(
        &self,
        extra: &ExtraColors,
        kept: Option<Option<MultiColor>>,
    ) -> Option<MultiColor> {
        if self.color_count(extra) < 2 {
            return None;
        }
        self.multi_color.or(kept).unwrap_or_else(|| {
            MultiColor::guess(&[self.product_name.as_deref(), Some(&self.color_name)])
        })
    }
}

macro_rules! re {
    ($s:expr) => {
        LazyLock::new(|| Regex::new($s).expect("valid regex"))
    };
}

/// The words that give a finish away, most telling first: "Silk Rainbow"
/// is silk, "Matte Clear" is matte. `frontend/src/lib/util/finish.ts` has
/// the same list for the forms.
static FINISH_WORDS: LazyLock<[(Finish, Regex); 8]> = LazyLock::new(|| {
    [
        (Finish::Glow, r"(?i)\bglow|\bluminous\b|phosphorescent"),
        (
            Finish::Sparkle,
            r"(?i)\bgalaxy\b|sparkl|glitter|twinkl|stardust",
        ),
        (Finish::Marble, r"(?i)\bmarble|\bgranite\b"),
        (Finish::Wood, r"(?i)\bwood|\bbamboo\b"),
        (Finish::Silk, r"(?i)\bsilk"),
        (Finish::Matte, r"(?i)\bmatte?\b"),
        (
            Finish::Translucent,
            r"(?i)translucent|transparent|\bclear\b",
        ),
        (Finish::Glossy, r"(?i)\bgloss(?:y)?\b"),
    ]
    .map(|(f, pattern)| (f, Regex::new(pattern).expect("valid regex")))
});
static CARBON_WORDS: LazyLock<Regex> = re!(r"(?i)\bcarbon[\s-]*fib(?:er|re)\b");
static GRADIENT_WORDS: LazyLock<Regex> =
    re!(r"(?i)rainbow|gradient|\bgradual|multi[\s-]?colou?r|colou?r[\s-]?chang");
static COEXTRUDED_WORDS: LazyLock<Regex> = re!(
    r"(?i)\bdual\b|\btri\b|co-?extru|(?:\b(?:dual|duo|bi|tri|two|three)[\s-]?(?:colou?r|tone))"
);

impl Finish {
    /// A finish from what a filament is called: its product line and color
    /// ("Silk Gold", "Galaxy Black") and its material code (PLA-SILK,
    /// PETG-CF). `None` when nothing says.
    pub fn guess(material_code: &str, names: &[Option<&str>]) -> Option<Finish> {
        let text = names
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        if let Some((finish, _)) = FINISH_WORDS.iter().find(|(_, re)| re.is_match(&text)) {
            return Some(*finish);
        }
        let code = material_code.to_ascii_uppercase();
        let has = |part: &str| code.split('-').skip(1).any(|p| p == part);
        if has("SILK") {
            Some(Finish::Silk)
        } else if has("MATTE") {
            Some(Finish::Matte)
        } else if has("WOOD") {
            Some(Finish::Wood)
        } else if code.split('-').skip(1).any(|p| p.starts_with("CF"))
            || CARBON_WORDS.is_match(&text)
        {
            Some(Finish::Carbon)
        } else {
            None
        }
    }
}

impl MultiColor {
    /// How a filament of several colors carries them, from what it is
    /// called ("Rainbow", "Dual Color Red-Blue"). `None` when nothing says.
    pub fn guess(names: &[Option<&str>]) -> Option<MultiColor> {
        let text = names
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        if GRADIENT_WORDS.is_match(&text) {
            Some(MultiColor::Gradient)
        } else if COEXTRUDED_WORDS.is_match(&text) {
            Some(MultiColor::Coextruded)
        } else {
            None
        }
    }
}

/// Whether `link` is an `http://` or `https://` address a browser can open.
pub(crate) fn is_web_link(link: &str) -> bool {
    url::Url::parse(link).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

pub(crate) fn trim_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Accepts `#abc`, `abc`, `#aabbcc` or `aabbcc`; returns `#AABBCC`.
pub fn normalize_hex(input: &str) -> Option<String> {
    let s = input.trim().trim_start_matches('#');
    let full = match s.len() {
        3 => s.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => s.to_string(),
        _ => return None,
    };
    full.chars()
        .all(|c| c.is_ascii_hexdigit())
        .then(|| format!("#{}", full.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links() {
        for ok in [
            "https://example.com/pla?color=red#top",
            "http://shop.example/item",
            "HTTPS://EXAMPLE.COM",
            "http://192.168.1.5:8080/x",
        ] {
            assert!(is_web_link(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JavaScript://example.com/%0aalert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "ftp://example.com/x",
            "example.com/pla",
            "//example.com/pla",
            "https://",
            "http:",
            "not a link",
            "",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }

    fn filament(json: serde_json::Value) -> NewFilament {
        let mut base = serde_json::json!({
            "brand_name": "Polymaker", "material_code": "pla", "color_name": "Red"
        });
        base.as_object_mut()
            .unwrap()
            .extend(json.as_object().unwrap().clone());
        let mut f: NewFilament = serde_json::from_value(base).unwrap();
        f.normalize();
        f
    }

    #[test]
    fn colors_come_as_a_list_or_as_two() {
        // The list wins, and the two old fields follow it.
        let f = filament(serde_json::json!({
            "color_hex": "#000000",
            "color_hexes": ["#f00", "00ff00", "nope", "#0000ff", "#FFFF00"]
        }));
        assert_eq!(f.color_hex.as_deref(), Some("#FF0000"));
        assert_eq!(f.color_hex_secondary.as_deref(), Some("#00FF00"));
        let extra = f.extra_colors(None);
        assert_eq!(extra.0, ["#0000FF", "#FFFF00"]);
        assert_eq!(extra.stored().as_deref(), Some("#0000FF,#FFFF00"));
        assert_eq!(
            color_list(f.color_hex.as_ref(), f.color_hex_secondary.as_ref(), &extra),
            ["#FF0000", "#00FF00", "#0000FF", "#FFFF00"]
        );
        assert!(f.check().is_ok());

        // An empty list clears every color.
        let f = filament(serde_json::json!({ "color_hex": "#000000", "color_hexes": [] }));
        assert_eq!((f.color_hex, f.color_hex_secondary), (None, None));

        // No list: the two fields, as before. A filament being changed
        // keeps its further colors while it still has a second.
        let kept = ExtraColors(vec!["#0000FF".into()]);
        let f = filament(serde_json::json!({
            "color_hex": "#111111", "color_hex_secondary": "#222222"
        }));
        assert_eq!(f.extra_colors(Some(&kept)), kept);
        assert_eq!(f.extra_colors(None), ExtraColors::default());
        let f = filament(serde_json::json!({ "color_hex": "#111111" }));
        assert_eq!(f.extra_colors(Some(&kept)), ExtraColors::default());
        // A second color alone is the first.
        let f = filament(serde_json::json!({ "color_hex_secondary": "#222222" }));
        assert_eq!(f.color_hex.as_deref(), Some("#222222"));
        assert_eq!(f.color_hex_secondary, None);

        let many: Vec<String> = (0..=MAX_COLORS).map(|i| format!("#00000{i}")).collect();
        assert!(
            filament(serde_json::json!({ "color_hexes": many }))
                .check()
                .is_err()
        );
        // What the database holds is read forgivingly.
        assert_eq!(
            ExtraColors::from(Some("#0000ff, junk,,#abc".to_string())).0,
            ["#0000FF", "#AABBCC"]
        );
        assert_eq!(ExtraColors::from(None).stored(), None);
    }

    #[test]
    fn finish_and_color_kind_sent_kept_or_guessed() {
        // Sent, even as null, it is what was sent.
        let f = filament(serde_json::json!({ "color_name": "Silk Gold", "finish": "matte" }));
        assert_eq!(f.finish_or(None), Some(Finish::Matte));
        let f = filament(serde_json::json!({ "color_name": "Silk Gold", "finish": null }));
        assert_eq!(f.finish_or(Some(Some(Finish::Glow))), None);
        // Left out: kept for a filament being changed, else guessed.
        let f = filament(serde_json::json!({ "color_name": "Silk Gold" }));
        assert_eq!(f.finish_or(Some(Some(Finish::Glow))), Some(Finish::Glow));
        assert_eq!(f.finish_or(Some(None)), None);
        assert_eq!(f.finish_or(None), Some(Finish::Silk));

        // One color is never multi-color.
        let f = filament(serde_json::json!({
            "color_name": "Rainbow", "color_hex": "#ff0000", "multi_color": "gradient"
        }));
        assert_eq!(f.multi_color_or(&ExtraColors::default(), None), None);
        let f = filament(serde_json::json!({
            "color_name": "Rainbow", "color_hexes": ["#ff0000", "#00ff00"]
        }));
        assert_eq!(
            f.multi_color_or(&ExtraColors::default(), None),
            Some(MultiColor::Gradient)
        );
        assert_eq!(
            f.multi_color_or(&ExtraColors::default(), Some(Some(MultiColor::Coextruded))),
            Some(MultiColor::Coextruded)
        );
    }

    #[test]
    fn finishes_are_guessed_from_names() {
        for (material, product, color, finish) in [
            ("PLA", Some("PLA Silk"), "Gold", Some(Finish::Silk)),
            ("PLA-SILK", None, "Gold", Some(Finish::Silk)),
            ("PLA", Some("PLA Matte"), "Charcoal", Some(Finish::Matte)),
            ("PLA", None, "Matt Black", Some(Finish::Matte)),
            ("PLA-MATTE", None, "Ivory", Some(Finish::Matte)),
            ("PLA", Some("PLA Galaxy"), "Purple", Some(Finish::Sparkle)),
            ("PLA", None, "Glitter Green", Some(Finish::Sparkle)),
            ("PLA", Some("PLA Glow"), "Green", Some(Finish::Glow)),
            ("PLA", None, "Glow in the Dark Blue", Some(Finish::Glow)),
            ("PLA", Some("PLA Marble"), "White", Some(Finish::Marble)),
            ("PLA", Some("Wood PLA"), "Walnut", Some(Finish::Wood)),
            (
                "PETG",
                Some("PETG Translucent"),
                "Teal",
                Some(Finish::Translucent),
            ),
            ("PETG", None, "Clear", Some(Finish::Translucent)),
            ("PETG", None, "Transparent Red", Some(Finish::Translucent)),
            ("PETG-CF", None, "Black", Some(Finish::Carbon)),
            (
                "PLA",
                Some("PLA Carbon Fiber"),
                "Black",
                Some(Finish::Carbon),
            ),
            ("PLA", Some("PLA Glossy"), "Red", Some(Finish::Glossy)),
            // The most telling word wins.
            ("PLA", Some("Silk Rainbow"), "Glow Mix", Some(Finish::Glow)),
            // Nothing says.
            ("PLA", Some("PLA Basic"), "Jade White", None),
            ("PETG", None, "Clearwater Blue", None),
            ("PLA", None, "Carbon Black", None),
            ("PA6-GF", None, "Black", None),
        ] {
            assert_eq!(
                Finish::guess(material, &[product, Some(color)]),
                finish,
                "{material} {product:?} {color}"
            );
        }
        for (name, kind) in [
            ("Rainbow", Some(MultiColor::Gradient)),
            ("Gradient Sunset", Some(MultiColor::Gradient)),
            ("Multicolor", Some(MultiColor::Gradient)),
            ("Dual Color Red-Blue", Some(MultiColor::Coextruded)),
            ("Tri-color Silk", Some(MultiColor::Coextruded)),
            ("Co-extruded Gold/Silver", Some(MultiColor::Coextruded)),
            ("Two-tone", Some(MultiColor::Coextruded)),
            ("Jade White", None),
        ] {
            assert_eq!(MultiColor::guess(&[Some(name)]), kind, "{name}");
        }
    }

    #[test]
    fn hex_normalization() {
        assert_eq!(normalize_hex("#fff").as_deref(), Some("#FFFFFF"));
        assert_eq!(normalize_hex("00ae42").as_deref(), Some("#00AE42"));
        assert_eq!(normalize_hex("#12345"), None);
        assert_eq!(normalize_hex("zzzzzz"), None);
    }
}
