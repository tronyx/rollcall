//! Shopify stores (Polymaker, eSUN, HATCHBOX and many others) expose product
//! JSON at `/products/<handle>.js`, which is more reliable than their HTML and
//! includes the selected variant (usually the color).

use crate::scraper::draft::Draft;
use rust_decimal::Decimal;
use serde::Deserialize;
use url::Url;

#[derive(Debug, Deserialize)]
pub struct Product {
    pub title: String,
    pub vendor: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub featured_image: Option<String>,
    #[serde(default)]
    pub variants: Vec<Variant>,
    #[serde(default)]
    pub options: Vec<ProductOption>,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Variant {
    pub id: u64,
    pub title: String,
    /// Price in minor units (cents).
    pub price: Option<i64>,
    #[serde(default)]
    pub option1: Option<String>,
    #[serde(default)]
    pub option2: Option<String>,
    #[serde(default)]
    pub option3: Option<String>,
    #[serde(default)]
    pub featured_image: Option<VariantImage>,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct VariantImage {
    pub src: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ProductOption {
    Named { name: String },
    Plain(String),
}

impl ProductOption {
    fn name(&self) -> &str {
        match self {
            Self::Named { name } => name,
            Self::Plain(n) => n,
        }
    }
}

/// `https://shop/products/handle?variant=1` → `https://shop/products/handle.js`
pub fn json_url(page: &Url) -> Option<Url> {
    let path = page.path().trim_end_matches('/');
    let idx = path.find("/products/")?;
    let handle_part = &path[idx..];
    if handle_part.len() <= "/products/".len() || handle_part.ends_with(".js") {
        return None;
    }
    let mut u = page.clone();
    u.set_path(&format!("{path}.js"));
    u.set_query(None);
    u.set_fragment(None);
    Some(u)
}

pub fn looks_like_shopify(html: &str) -> bool {
    html.contains("cdn.shopify.com") || html.contains("Shopify.theme")
}

/// What shops call the option the color is picked with.
const COLOR_OPTIONS: &[&str] = &[
    "color",
    "colour",
    "colors",
    "colours",
    "filament color",
    "filament colour",
    "color code",
    "colour code",
    "farbe",
    "kolor",
];

/// What a product's JSON gave.
pub struct Extracted {
    pub draft: Draft,
    /// The description, for the regex pass.
    pub text: String,
    /// The link names a variant the shop no longer has, of a product in
    /// several colors: the page shows its first color, not the link's.
    pub color_gone: bool,
}

pub fn extract(p: &Product, page: &Url) -> Extracted {
    // Use the option named Color/Colour when present, else the variant title.
    let color_idx = p
        .options
        .iter()
        .position(|o| COLOR_OPTIONS.contains(&o.name().trim().to_lowercase().as_str()));
    let color_of = |v: &Variant| match color_idx {
        Some(0) => v.option1.clone(),
        Some(1) => v.option2.clone(),
        Some(2) => v.option3.clone(),
        _ => (p.variants.len() > 1 && v.title != "Default Title").then(|| v.title.clone()),
    };

    let first = p.variants.first();
    let wanted = page
        .query_pairs()
        .find(|(k, v)| k == "variant" && !v.is_empty())
        .map(|(_, id)| p.variants.iter().find(|v| v.id.to_string() == id));
    let color_gone = wanted == Some(None)
        && p.variants
            .iter()
            .any(|v| first.is_some_and(|f| color_of(v) != color_of(f)));
    let variant = match wanted {
        Some(Some(v)) => Some(v),
        _ if color_gone => None,
        _ => first,
    };
    let color = variant.and_then(color_of);

    let mut image = variant
        .and_then(|v| v.featured_image.as_ref().map(|i| i.src.clone()))
        .or_else(|| p.featured_image.clone());
    if let Some(src) = image.as_mut().filter(|s| s.starts_with("//")) {
        *src = format!("https:{src}");
    }

    // Every color at one price: the gone one's too.
    let price = variant
        .or(first)
        .and_then(|v| v.price)
        .filter(|price| variant.is_some() || p.variants.iter().all(|v| v.price == Some(*price)));
    let draft = Draft {
        title: Some(p.title.clone()),
        brand_name: p.vendor.clone(),
        color_name: color,
        image_url: image,
        price: price.map(|c| Decimal::new(c, 2)),
        ..Default::default()
    };
    let text = p.description.as_deref().map(strip_tags).unwrap_or_default();
    Extracted {
        draft,
        text,
        color_gone,
    }
}

fn strip_tags(html: &str) -> String {
    scraper::Html::parse_fragment(html)
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_url_from_product_page() {
        let u = Url::parse("https://us.polymaker.com/products/polyterra-pla?variant=42").unwrap();
        assert_eq!(
            json_url(&u).unwrap().as_str(),
            "https://us.polymaker.com/products/polyterra-pla.js"
        );
        assert!(json_url(&Url::parse("https://example.com/collections/all").unwrap()).is_none());
    }

    #[test]
    fn picks_requested_variant_color() {
        let p: Product =
            serde_json::from_str(include_str!("../../../tests/fixtures/shopify_product.json"))
                .unwrap();
        let u = Url::parse("https://shop.example/products/polyterra-pla?variant=222").unwrap();
        let Extracted {
            draft: d,
            text,
            color_gone,
        } = extract(&p, &u);
        assert!(!color_gone);
        assert_eq!(d.brand_name.as_deref(), Some("Polymaker"));
        assert_eq!(d.color_name.as_deref(), Some("Fossil Grey"));
        assert_eq!(d.price, Some(Decimal::new(2299, 2)));
        assert_eq!(
            d.image_url.as_deref(),
            Some("https://cdn.shopify.com/grey.jpg")
        );
        assert!(text.contains("Nozzle Temperature"));
    }

    fn product(option: &str, variants: &[(u64, &str, i64)]) -> Product {
        serde_json::from_value(serde_json::json!({
            "title": "Acme PLA",
            "options": [{ "name": option }, { "name": "Size" }],
            "variants": variants.iter().map(|(id, color, price)| serde_json::json!({
                "id": id, "title": format!("{color} / 1kg"), "price": price,
                "option1": color, "option2": "1kg",
            })).collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    fn read(p: &Product, query: &str) -> (Option<String>, Option<Decimal>, bool) {
        let u = Url::parse(&format!("https://acme.test/products/pla{query}")).unwrap();
        let e = extract(p, &u);
        (e.draft.color_name, e.draft.price, e.color_gone)
    }

    #[test]
    fn a_variant_that_is_gone_gives_no_color() {
        let price = Some(Decimal::new(1999, 2));
        let p = product("Color", &[(1, "Black", 1999), (2, "White", 1999)]);
        assert_eq!(read(&p, "?variant=2"), (Some("White".into()), price, false));
        assert_eq!(read(&p, "?variant=3"), (None, price, true));
        // Without one, the page shows its first color.
        assert_eq!(read(&p, ""), (Some("Black".into()), price, false));
        assert_eq!(read(&p, "?variant="), (Some("Black".into()), price, false));
        // Which price was the gone one's?
        let p = product("Color", &[(1, "Black", 1999), (2, "Gold", 2499)]);
        assert_eq!(read(&p, "?variant=3"), (None, None, true));
        // A page for one color: another size of it is gone, not the color.
        let p = product("Color", &[(1, "Black", 1999), (2, "Black", 1999)]);
        assert_eq!(read(&p, "?variant=3"), (Some("Black".into()), price, false));
    }

    #[test]
    fn a_color_option_by_other_names() {
        for name in ["Filament Color", "Color Code", "COLOUR", "Farbe"] {
            let p = product(name, &[(1, "Black", 1999), (2, "White", 1999)]);
            assert_eq!(read(&p, "?variant=2").0.as_deref(), Some("White"), "{name}");
        }
    }
}
