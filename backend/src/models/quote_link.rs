//! The link a customer opens their quote with, and what it shows them.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where a quote's link stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuoteLinkState {
    /// It can be accepted.
    Open,
    Accepted,
    /// The quote says something else now than when the link was made.
    Changed,
    Expired,
    /// The order isn't an open quote any more.
    Closed,
}

/// The last link made for an order's customer, as the shop sees it. The link
/// itself is shown only once, when it's made.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct QuoteLink {
    pub state: QuoteLinkState,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    /// The name the customer typed as they accepted.
    pub accepted_name: Option<String>,
    /// Whether the order says something else now than what was sent.
    pub changed: bool,
    /// The PDF the customer sees, among the order's documents.
    pub document_id: Option<Uuid>,
}

/// `POST /api/orders/{id}/quote-link`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct NewQuoteLink {
    /// The order's `version` the PDF was made from: refused if the order
    /// changed since.
    pub version: i32,
    /// The quote's PDF in base64, at most 5 MB: the one the customer sees.
    pub pdf: String,
}

/// A link just made.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct MadeQuoteLink {
    /// The link's secret: the customer's address is `/quote#` and this. It
    /// isn't kept, so it can't be shown again.
    pub token: String,
    pub order: super::Order,
}

/// Whether customers can be sent links to their quotes.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct QuoteLinksEnabled {
    /// Off until an admin turns it on, in the server settings.
    pub enabled: bool,
    /// Where the links start: `PUBLIC_URL`'s address, like
    /// `https://rollcall.example.com`. Null when it isn't set.
    pub origin: Option<String>,
}

/// What a customer's browser sends: the part of the link after the `#`.
#[derive(Deserialize, utoipa::ToSchema)]
pub struct QuoteToken {
    pub token: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct AcceptQuote {
    pub token: String,
    /// The customer's name, as they type it.
    pub name: String,
}

/// A line of the quote, as its customer sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CustomerQuoteItem {
    pub description: String,
    /// The filament it's printed in, if chosen.
    #[serde(default)]
    pub filament: Option<String>,
    pub quantity: i32,
    pub unit_price: Decimal,
}

/// A quote as its customer sees it: what its PDF says, and nothing the shop
/// keeps to itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CustomerQuote {
    pub number: i32,
    pub customer_name: Option<String>,
    pub currency: String,
    pub ordered_on: NaiveDate,
    pub valid_until: Option<NaiveDate>,
    pub items: Vec<CustomerQuoteItem>,
    pub subtotal: Decimal,
    pub discount: Decimal,
    pub shipping: Decimal,
    /// Tax added to the prices, and tax already inside them.
    pub tax: Decimal,
    pub tax_included: Decimal,
    pub total: Decimal,
    /// What it asks for before the work starts, if anything.
    pub deposit: Option<Decimal>,
    pub note: Option<String>,
}

/// What a customer's link opens.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CustomerQuoteView {
    pub state: QuoteLinkState,
    pub business_name: Option<String>,
    /// The rest only while it can be accepted, or once it was.
    pub business_details: Option<String>,
    pub logo: Option<String>,
    pub quote: Option<CustomerQuote>,
    pub has_pdf: bool,
    pub accepted_at: Option<DateTime<Utc>>,
    pub accepted_name: Option<String>,
}
