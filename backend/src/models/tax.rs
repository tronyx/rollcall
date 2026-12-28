//! Tax: a shop's tax settings and the tax rates it keeps.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// `GET` and `PUT /api/orders/tax`: whether the shop works tax out from
/// saved rates, and what its invoices say about it. Off, an order has the
/// one Tax amount typed on it and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TaxSettings {
    #[serde(default)]
    pub enabled: bool,
    /// The two-letter code of the country the shop is registered in for
    /// tax, such as US or GB.
    #[serde(default)]
    pub country: Option<String>,
    /// What its tax ID is called there, such as "VAT number".
    #[serde(default)]
    pub tax_id_label: Option<String>,
    #[serde(default)]
    pub tax_id: Option<String>,
}

/// One part of a tax rate, such as a state's or a city's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TaxRatePart {
    pub name: String,
    /// A percent, with up to six decimals: 9.975 is 9.975%.
    pub rate: Decimal,
}

/// A tax rate the shop keeps, as `GET /api/orders/tax-rates` lists it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaxRate {
    pub id: Uuid,
    /// The shop's own name for it, such as "Austin, TX" or "Craft fair".
    pub name: String,
    /// What customers see on an invoice: Sales tax, VAT, GST.
    pub label: String,
    /// Where it's suggested for an address: a country's two-letter code,
    /// a region (a state or province), and postcode beginnings. A rate
    /// with none of them is only picked by hand.
    pub country: Option<String>,
    pub region: Option<String>,
    pub postal_prefixes: Vec<String>,
    /// For orders collected from the shop.
    pub is_home: bool,
    /// The prices have the tax in them already, as VAT prices usually do.
    pub prices_include: bool,
    /// Shipping is taxed along with the items.
    pub shipping_taxed: bool,
    /// Each part is a tax of its own, rounded by itself (Canada's GST and
    /// Quebec's QST). Otherwise the parts are added up and rounded once.
    pub round_each: bool,
    /// The day the rate was last checked with the tax authority.
    pub checked_on: Option<NaiveDate>,
    /// Hidden from new orders; still named on the orders that used it.
    pub archived_at: Option<DateTime<Utc>>,
    /// One to eight, in order.
    pub parts: Vec<TaxRatePart>,
    /// The parts added up.
    pub total: Decimal,
}

/// `POST /api/orders/tax-rates`, `PUT /api/orders/tax-rates/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewTaxRate {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub postal_prefixes: Vec<String>,
    #[serde(default)]
    pub is_home: bool,
    #[serde(default)]
    pub prices_include: bool,
    #[serde(default)]
    pub shipping_taxed: bool,
    #[serde(default)]
    pub round_each: bool,
    /// Left out, a new rate is checked today (UTC) and a changed one keeps
    /// its day.
    #[serde(default)]
    pub checked_on: Option<NaiveDate>,
    pub parts: Vec<TaxRatePart>,
}
