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

/// How an order's tax is set: typed as one amount, worked out from a rate,
/// or none, for a reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaxMode {
    /// The one Tax amount typed on the order, as before tax was turned on.
    #[default]
    Manual,
    /// Worked out from the rate the order copied.
    Rate,
    /// No tax, with the reason why.
    Untaxed,
}

crate::text_enum!(TaxMode {
    Manual => "manual", Rate => "rate", Untaxed => "untaxed"
});

/// Who collects an order's tax and pays it over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaxCollectedBy {
    /// The shop.
    #[default]
    Seller,
    /// The marketplace it was sold on, such as Etsy.
    Marketplace,
    /// It can't be told.
    Unknown,
}

crate::text_enum!(TaxCollectedBy {
    Seller => "seller", Marketplace => "marketplace", Unknown => "unknown"
});

/// Whether a customer pays tax.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomerTaxStatus {
    #[default]
    Taxable,
    /// Has a certificate: resale, a charity, school or government.
    Exempt,
    /// A business elsewhere that accounts for the VAT itself.
    ReverseCharge,
}

crate::text_enum!(CustomerTaxStatus {
    Taxable => "taxable", Exempt => "exempt", ReverseCharge => "reverse_charge"
});

/// Why a customer is exempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExemptReason {
    /// Buys to resell.
    Resale,
    /// A charity.
    Nonprofit,
    /// A school or government.
    Government,
    Other,
}

crate::text_enum!(ExemptReason {
    Resale => "resale", Nonprofit => "nonprofit", Government => "government", Other => "other"
});

/// A customer's tax: whether they pay it, an exemption, and their tax ID.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CustomerTax {
    #[serde(default)]
    pub status: CustomerTaxStatus,
    /// Why they're exempt: needed for an exempt customer, and kept only for
    /// one.
    #[serde(default)]
    pub exempt_reason: Option<ExemptReason>,
    /// The state or region the exemption is for; null for anywhere.
    #[serde(default)]
    pub exempt_region: Option<String>,
    /// The certificate's number.
    #[serde(default)]
    pub exempt_certificate: Option<String>,
    /// The last day it counts; null if it doesn't end.
    #[serde(default)]
    pub exempt_until: Option<NaiveDate>,
    /// Their EIN, VAT or GST number. A reverse-charge customer needs one.
    #[serde(default)]
    pub tax_id: Option<String>,
}

/// Why an order has no tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UntaxedReason {
    /// Bought to sell on.
    Resale,
    /// A charity, school or government.
    ExemptBuyer,
    /// Sent to a place the shop isn't registered to collect tax in.
    NotRegisteredThere,
    /// The shop isn't registered to collect tax.
    NotRegistered,
    /// Sent abroad.
    Export,
    /// A business in another EU country.
    EuBusiness,
    /// The customer accounts for the tax themselves.
    ReverseCharge,
    /// Another reason, said in the note.
    Other,
}

crate::text_enum!(UntaxedReason {
    Resale => "resale", ExemptBuyer => "exempt_buyer",
    NotRegisteredThere => "not_registered_there", NotRegistered => "not_registered",
    Export => "export", EuBusiness => "eu_business", ReverseCharge => "reverse_charge",
    Other => "other"
});

/// Where an order's rate came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaxRateSource {
    /// Copied from one of the shop's saved rates.
    Saved,
    /// Typed for this order.
    Typed,
}

crate::text_enum!(TaxRateSource { Saved => "saved", Typed => "typed" });

/// `tax_details` on `POST /api/orders` and `PUT /api/orders/{id}`: how the
/// order's tax is set. Left out, a new order has the `tax` sent (or none),
/// and a saved one keeps how its tax was set: one worked out from a rate is
/// worked out again from its copy, unless a different `tax` is sent, which
/// becomes the order's own typed amount.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct TaxChoice {
    pub mode: TaxMode,
    /// With `rate`: a saved rate to copy as it is now. Left out, the order's
    /// own copy, or the `parts` sent.
    #[serde(default)]
    pub rate_id: Option<Uuid>,
    /// With `rate`: a rate typed for this order, in one to eight parts.
    #[serde(default)]
    pub parts: Option<Vec<TaxRatePart>>,
    /// With `rate`, in place of the rate's own: its name, what invoices call
    /// it, and its three switches.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub prices_include: Option<bool>,
    #[serde(default)]
    pub shipping_taxed: Option<bool>,
    #[serde(default)]
    pub round_each: Option<bool>,
    /// With `untaxed`: why. `other` needs a note.
    #[serde(default)]
    pub untaxed_reason: Option<UntaxedReason>,
    #[serde(default)]
    pub untaxed_note: Option<String>,
}

/// One part of an order's rate, with what it was worked out on.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct OrderTaxPart {
    pub name: String,
    pub rate: Decimal,
    pub taxable_amount: Decimal,
    pub tax_amount: Decimal,
}

/// An order's own copy of the rate it uses, or why it has no tax. Changing
/// or deleting the saved rate changes none of it.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct OrderTax {
    /// The saved rate it was copied from, while that's kept.
    pub rate_id: Option<Uuid>,
    pub name: String,
    pub label: String,
    /// Null for an order with no tax.
    pub source: Option<TaxRateSource>,
    pub prices_include: bool,
    pub shipping_taxed: bool,
    pub round_each: bool,
    /// Where it was sold to, when the rate was picked.
    pub country: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    pub parts: Vec<OrderTaxPart>,
    /// The parts added up.
    pub total_rate: Decimal,
    /// The shipping after its share of the discount, and its tax.
    pub shipping_net: Option<Decimal>,
    pub shipping_tax: Option<Decimal>,
    pub untaxed_reason: Option<UntaxedReason>,
    pub untaxed_note: Option<String>,
    /// The shop's tax ID when the tax was set.
    pub seller_tax_id: Option<String>,
    /// The tax was typed over the one worked out: the order is `manual`,
    /// and this is kept to go back to.
    pub changed_by_hand: bool,
}

/// The rate `POST /api/orders/totals` suggests for an order's address and
/// delivery, or why it has none.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct TaxSuggestion {
    pub rate: Option<TaxRate>,
    /// Rates that fit as well as each other, for the seller to pick from.
    pub ties: Vec<TaxRate>,
    /// Why there's no suggestion, to show.
    pub message: Option<String>,
    /// For an exempt or reverse-charge customer: no tax, and why. Comes in
    /// place of a rate.
    pub untaxed_reason: Option<UntaxedReason>,
    pub untaxed_note: Option<String>,
    /// To show with the suggestion, such as an exemption that has ended.
    pub warning: Option<String>,
}

/// One item's share in `POST /api/orders/totals`, in the order sent.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ItemTotals {
    pub taxable: bool,
    /// Its share of the discount and of the tax, when worked out.
    pub discount_share: Option<Decimal>,
    pub tax_amount: Option<Decimal>,
}

/// `POST /api/orders/totals`: what an order would come to. Saves nothing.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrderTotals {
    pub subtotal: Decimal,
    pub discount: Decimal,
    pub shipping: Decimal,
    /// Tax added on top.
    pub tax: Decimal,
    /// Tax already inside the prices.
    pub tax_included: Decimal,
    pub total: Decimal,
    pub before_tax: Decimal,
    pub tax_mode: TaxMode,
    pub tax_details: Option<OrderTax>,
    pub items: Vec<ItemTotals>,
    /// Only while tax is on in Shop settings.
    pub suggestion: Option<TaxSuggestion>,
}

/// `POST /api/orders/totals?order_id=`: the order being changed, whose own
/// rate copy a preview uses.
#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
pub struct TotalsQuery {
    pub order_id: Option<Uuid>,
}

/// `GET /api/orders/tax-report`: the days of the period, both counted.
#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
pub struct TaxReportQuery {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// A period's sales and tax, one table per currency with nothing
/// converted. Sales count on the day they were ordered, credit notes on
/// their own day. Quotes and cancelled orders are left out. A report from
/// the rates and choices the shop entered, not a tax return.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaxReport {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub currencies: Vec<CurrencyTaxReport>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CurrencyTaxReport {
    pub currency: String,
    pub summary: TaxSummary,
    /// The shop's own taxed sales by place and rate.
    pub places: Vec<TaxByPlace>,
    /// Sales with no tax, by why.
    pub untaxed: Vec<UntaxedSales>,
    /// Sales whose tax a marketplace collected, by marketplace.
    pub marketplaces: Vec<MarketplaceSales>,
    /// Orders worth a second look before filing.
    pub checks: Vec<TaxCheck>,
    /// One line per order and per credit note, for the CSV.
    pub lines: Vec<TaxReportLine>,
}

/// Amounts are before tax and after discount, shipping included.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct TaxSummary {
    /// The orders sold in the period.
    pub orders: u32,
    pub sales: Decimal,
    /// Of sales, the shipping.
    pub shipping: Decimal,
    /// Of sales, those whose tax a marketplace collected.
    pub marketplace_sales: Decimal,
    /// Of sales, those with no tax.
    pub untaxed_sales: Decimal,
    /// The rest: sales the shop collected tax on.
    pub taxed_sales: Decimal,
    pub tax_collected: Decimal,
    /// What credit notes in the period took back, before tax.
    pub credited_sales: Decimal,
    /// The tax credit notes in the period gave back.
    pub tax_refunded: Decimal,
    /// tax_collected - tax_refunded.
    pub tax_to_pay: Decimal,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaxByPlace {
    pub country: Option<String>,
    pub region: Option<String>,
    /// The rate's label, or "Typed tax" for tax typed on the order.
    pub name: String,
    /// The rate in percent; null for typed tax.
    pub rate: Option<Decimal>,
    pub orders: u32,
    /// What the tax was worked out on.
    pub taxed: Decimal,
    pub tax: Decimal,
    /// Tax given back by credit notes in the period.
    pub refunded: Decimal,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UntaxedSales {
    /// An untaxed reason, or `not_said` for an order with no tax and no
    /// reason.
    pub reason: String,
    pub orders: u32,
    pub sales: Decimal,
    /// The orders' notes, such as a certificate number.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MarketplaceSales {
    pub source: String,
    pub orders: u32,
    pub sales: Decimal,
    /// What it says it collected. Keep its own report too.
    pub tax: Decimal,
}

/// Why an order needs a second look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaxCheckWhy {
    /// Its tax was typed, not worked out from a rate.
    TypedTax,
    /// Who collected its tax can't be told.
    CollectedByUnknown,
    /// It has no tax and says no reason.
    UntaxedNoReason,
    /// Shipped, with tax, and no address to say where.
    NoAddress,
    /// Cancelled with money still on it.
    CancelledWithMoney,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaxCheck {
    pub order_id: Uuid,
    pub number: i32,
    pub why: TaxCheckWhy,
}

/// A sale, or a credit note with its amounts below 0.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TaxReportLine {
    /// `sale` or `credit`.
    pub kind: String,
    pub order_id: Uuid,
    pub number: i32,
    pub invoice_number: Option<i32>,
    /// "CN-1" on a credit note's line.
    pub credit_number: Option<String>,
    pub date: NaiveDate,
    pub country: Option<String>,
    pub region: Option<String>,
    /// The rate's label, or why there was no tax.
    pub tax_name: Option<String>,
    pub rate: Option<Decimal>,
    pub tax_mode: TaxMode,
    pub collected_by: TaxCollectedBy,
    pub source: Option<String>,
    pub sales: Decimal,
    pub shipping: Decimal,
    pub tax: Decimal,
}
