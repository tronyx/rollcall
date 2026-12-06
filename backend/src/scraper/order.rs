//! Reads the filament in a pasted order email or receipt: each line that
//! names a filament material is an item, with its brand, color, weight,
//! how many and its price from the lines around it. No AI and nothing
//! fetched; the person checks each item before adding it.

use super::{brands, colors, heuristics};
use regex::Regex;
use rust_decimal::Decimal;
use serde::Serialize;
use std::sync::LazyLock;

/// The most text read, and items returned.
pub const MAX_TEXT: usize = 200_000;
const MAX_ITEMS: usize = 100;
/// Lines after an item's name that can hold its quantity and price.
const CONTEXT_LINES: usize = 4;

/// One filament in an order.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct OrderItem {
    /// The line it was read from, to check it against.
    pub line: String,
    pub brand_name: Option<String>,
    pub material_code: String,
    pub color_name: Option<String>,
    pub color_hex: Option<String>,
    /// How it looks printed, when the line says ("Silk", "Matte").
    pub finish: Option<crate::models::Finish>,
    /// One spool's filament weight.
    pub weight_g: Option<Decimal>,
    pub diameter_mm: Option<Decimal>,
    /// Spools: the quantity times any pack size.
    pub quantity: u32,
    /// What one spool cost, when a price is found.
    pub unit_price: Option<Decimal>,
    pub currency: Option<String>,
}

macro_rules! re {
    ($s:expr) => {
        LazyLock::new(|| Regex::new($s).expect("valid regex"))
    };
}

static QTY: LazyLock<Regex> =
    re!(r"(?i)\b(?:qty|quantity|anzahl|quantité|cantidad)\s*[:.]?\s*x?\s*(\d{1,3})\b");
static TIMES: LazyLock<Regex> = re!(r"(?i)(?:^|\s)(\d{1,3})\s*[x×]\s+\S|\s[x×]\s*(\d{1,3})\s*$");
static PACK: LazyLock<Regex> = re!(
    r"(?i)\b(\d{1,2})\s*-?\s*(?:pack|pcs|pieces|rolls|spools)\b|\bpack\s+of\s+(\d{1,2})\b|\b(\d{1,2})\s*[x×]\s*1\s*kg\b"
);
static PRICE: LazyLock<Regex> = re!(
    r"(?i)(?:(US\$|CA\$|A\$|\$|€|£)\s?(\d{1,5}(?:[.,]\d{2})))|(?:(\d{1,5}(?:[.,]\d{2}))\s?(€|£|(?:USD|EUR|GBP|CAD|AUD)\b))"
);
static DOMAIN: LazyLock<Regex> = re!(r"(?i)(?:@|https?://|www\.)([a-z0-9.-]+\.[a-z]{2,})");
/// Order lines that aren't items, even when they name a material.
static NOT_ITEM: LazyLock<Regex> =
    re!(r"(?i)^\s*(?:subtotal|total|shipping|tax|discount|you saved|order\s*(?:#|number|total))");

fn currency(sym: &str) -> &'static str {
    match sym.to_ascii_uppercase().as_str() {
        "€" | "EUR" => "EUR",
        "£" | "GBP" => "GBP",
        "CA$" | "CAD" => "CAD",
        "A$" | "AUD" => "AUD",
        _ => "USD",
    }
}

fn price_in(line: &str) -> Option<(Decimal, &'static str)> {
    let c = PRICE.captures(line)?;
    let (sym, amount) = match (c.get(1), c.get(2), c.get(3), c.get(4)) {
        (Some(s), Some(a), _, _) => (s.as_str(), a.as_str()),
        (_, _, Some(a), Some(s)) => (s.as_str(), a.as_str()),
        _ => return None,
    };
    let amount: Decimal = amount.replace(',', ".").parse().ok()?;
    (amount > Decimal::ZERO).then(|| (amount, currency(sym)))
}

fn quantity_in(line: &str) -> Option<u32> {
    if let Some(c) = QTY.captures(line) {
        return c[1].parse().ok();
    }
    let c = TIMES.captures(line)?;
    c.get(1).or(c.get(2))?.as_str().parse().ok()
}

fn pack_in(line: &str) -> Option<u32> {
    let c = PACK.captures(line)?;
    c.get(1)
        .or(c.get(2))
        .or(c.get(3))?
        .as_str()
        .parse()
        .ok()
        .filter(|n: &u32| (2..=50).contains(n))
}

/// The brand of a store a domain in the text belongs to, such as the
/// sender of a Bambu Lab store email.
fn store_brand(text: &str) -> Option<&'static str> {
    DOMAIN
        .captures_iter(text)
        .find_map(|c| brands::from_host(&c[1]))
}

/// The filament items in an order email's text, in order.
pub fn parse(text: &str) -> Vec<OrderItem> {
    let text = &text[..heuristics::floor_char_boundary(text, text.len().min(MAX_TEXT))];
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let store = store_brand(text);
    let is_item = |l: &str| {
        l.chars().count() <= 300
            && !NOT_ITEM.is_match(l)
            && heuristics::detect_material(l).is_some()
    };
    let mut items: Vec<OrderItem> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if items.len() >= MAX_ITEMS {
            break;
        }
        if !is_item(line) {
            continue;
        }
        // The item's own line, then the ones up to the next item.
        let context: Vec<&str> = std::iter::once(*line)
            .chain(
                lines[i + 1..]
                    .iter()
                    .take(CONTEXT_LINES)
                    .take_while(|l| !is_item(l))
                    .copied(),
            )
            .collect();
        let quantity = context
            .iter()
            .find_map(|l| quantity_in(l))
            .unwrap_or(1)
            .max(1);
        let pack = pack_in(line).unwrap_or(1);
        let price = context.iter().find_map(|l| price_in(l));
        let color_name = colors::find_in_title(line);
        let material_code = heuristics::detect_material(line).unwrap_or("PLA");
        let item = OrderItem {
            line: line.to_string(),
            brand_name: brands::find_in_text(line).or(store).map(str::to_string),
            finish: crate::models::Finish::guess(material_code, &[Some(line)]),
            material_code: material_code.to_string(),
            color_hex: color_name
                .as_deref()
                .and_then(colors::hex_for)
                .map(str::to_string),
            color_name,
            weight_g: heuristics::detect_weight_g(line),
            diameter_mm: heuristics::detect_diameter(line),
            quantity: (quantity * pack).min(999),
            unit_price: price.map(|(p, _)| (p / Decimal::from(pack)).round_dp(2)),
            currency: price.map(|(_, c)| c.to_string()),
        };
        // An email often lists an item twice (a summary and the details).
        if !items.iter().any(|x| x.line == item.line) {
            items.push(item);
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_amazon_order() {
        let text = "Hello Chris,\nThanks for your order.\n\n\
            SUNLU PLA+ Filament 1.75mm, 1kg Spool, Black\n\
            Quantity: 2\n$19.99\n\n\
            ELEGOO PETG Filament 1.75mm Dark Blue 1KG 2-Pack\n\
            Qty: 1\n$32.99\n\n\
            Subtotal: $72.97\nShipping: $0.00\nOrder Total: $72.97\n";
        let items = parse(text);
        assert_eq!(items.len(), 2, "{items:#?}");
        let a = &items[0];
        assert_eq!(a.brand_name.as_deref(), Some("SUNLU"));
        assert_eq!(a.material_code, "PLA+");
        assert_eq!(a.color_name.as_deref(), Some("Black"));
        assert_eq!(a.weight_g, Some(Decimal::from(1000)));
        assert_eq!(a.diameter_mm, Some(Decimal::new(175, 2)));
        assert_eq!(a.quantity, 2);
        assert_eq!(a.unit_price, Some(Decimal::new(1999, 2)));
        assert_eq!(a.currency.as_deref(), Some("USD"));
        let b = &items[1];
        assert_eq!(b.material_code, "PETG");
        assert_eq!(b.color_name.as_deref(), Some("Dark Blue"));
        // A 2-pack is two spools, at half the price each.
        assert_eq!(b.quantity, 2);
        assert_eq!(b.unit_price, Some(Decimal::new(1650, 2)));
    }

    #[test]
    fn takes_the_brand_from_the_store() {
        let text = "From: Bambu Lab <no-reply@us.store.bambulab.com>\n\
            PLA Matte - Charcoal (11101) / Refill 3 × 34,99 €\n\
            PETG HF - Jade White / Filament with spool x 1 22,99 €\n";
        let items = parse(text);
        assert_eq!(items.len(), 2, "{items:#?}");
        assert_eq!(items[0].brand_name.as_deref(), Some("Bambu Lab"));
        assert_eq!(items[0].material_code, "PLA-MATTE");
        assert_eq!(items[0].finish, Some(crate::models::Finish::Matte));
        assert_eq!(items[0].quantity, 3);
        assert_eq!(items[0].unit_price, Some(Decimal::new(3499, 2)));
        assert_eq!(items[0].currency.as_deref(), Some("EUR"));
        assert_eq!(items[1].quantity, 1);
        assert_eq!(items[1].material_code, "PETG");
    }

    #[test]
    fn skips_what_isnt_filament() {
        assert!(parse("Order total: $12.00\nDisplay cable\nThanks!").is_empty());
        // The same line twice is one item.
        assert_eq!(parse("Overture PLA Red\nOverture PLA Red\n").len(), 1);
    }
}
