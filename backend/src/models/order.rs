//! Orders: what you sell, who to, and where each order is up to.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Where an order is up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Priced, not agreed yet.
    Quote,
    /// Agreed: to be printed.
    Confirmed,
    Printing,
    /// Printed in parts that are being put together.
    Assembling,
    /// Printed and ready to ship, be picked up or be dropped off.
    Ready,
    /// Printed and waiting for the customer to collect it. It isn't late,
    /// whatever its due date.
    Pickup,
    /// Printed and waiting for you to drop it off. Late once its due date
    /// has passed.
    Delivery,
    Shipped,
    /// Delivered or picked up: nothing left to do.
    Completed,
    Cancelled,
}

crate::text_enum!(OrderStatus {
    Quote => "quote", Confirmed => "confirmed", Printing => "printing",
    Assembling => "assembling", Ready => "ready", Pickup => "pickup",
    Delivery => "delivery", Shipped => "shipped",
    Completed => "completed", Cancelled => "cancelled"
});

/// Whether a customer is a person or a business.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomerKind {
    #[default]
    Person,
    /// Its name is in `company`; `name` is who to deal with there.
    Business,
}

crate::text_enum!(CustomerKind {
    Person => "person", Business => "business"
});

/// How an order reaches its customer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMethod {
    /// Sent with a carrier.
    #[default]
    Ship,
    /// The customer collects it.
    Pickup,
    /// You drop it off.
    Delivery,
}

crate::text_enum!(DeliveryMethod {
    Ship => "ship", Pickup => "pickup", Delivery => "delivery"
});

/// Money paid toward an order, or given back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaymentKind {
    #[default]
    Payment,
    Refund,
}

crate::text_enum!(PaymentKind {
    Payment => "payment", Refund => "refund"
});

/// What a login does in a shop: owns it, works it as staff (orders,
/// customers, payments), or only looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShopRole {
    Owner,
    Staff,
    Viewer,
}

crate::text_enum!(ShopRole {
    Owner => "owner", Staff => "staff", Viewer => "viewer"
});

/// A member's role in a shop they were added to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Staff,
    Viewer,
}

/// `GET /api/orders/shop`: the shop this login works in.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ShopAccess {
    pub owner_id: Uuid,
    pub owner_name: String,
    pub role: ShopRole,
}

/// Someone the shop is shared with.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ShopMember {
    pub user_id: Uuid,
    pub username: String,
    pub role: ShopRole,
    pub created_at: DateTime<Utc>,
}

/// An invite the shop sent that hasn't been answered yet.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ShopInvite {
    pub user_id: Uuid,
    pub username: String,
    pub role: ShopRole,
    pub created_at: DateTime<Utc>,
    /// When it runs out, unanswered.
    #[sqlx(skip)]
    pub expires_at: DateTime<Utc>,
}

/// An invite into someone's shop, for the login it was sent to.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ShopInvitation {
    pub owner_id: Uuid,
    pub owner_name: String,
    pub role: ShopRole,
    pub created_at: DateTime<Utc>,
    /// When it runs out, unanswered.
    #[sqlx(skip)]
    pub expires_at: DateTime<Utc>,
}

/// `POST /api/orders/invites`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewShopMember {
    pub username: String,
    pub role: MemberRole,
}

/// Someone you sell to.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Customer {
    pub id: Uuid,
    /// A person's name; for a business, who to deal with there (the
    /// business's name again when there's no one in particular).
    pub name: String,
    pub kind: CustomerKind,
    /// A business's name; null for a person.
    pub company: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    /// Words of your own to group them by, in alphabetical order.
    pub tags: Vec<String>,
    /// Whether they pay tax, and their tax ID.
    pub tax: crate::models::CustomerTax,
    /// How many days they have to pay an invoice; null for your usual.
    pub payment_days: Option<i32>,
    /// Where to ship to: Home, Work and so on, oldest first.
    pub addresses: Vec<Address>,
    pub created_at: DateTime<Utc>,
    /// When they were archived, which leaves them out of the lists; null
    /// if they aren't.
    pub archived_at: Option<DateTime<Utc>>,
    /// Their orders, quotes and cancelled ones included.
    pub order_count: i64,
    /// What their orders came to, by currency, leaving out quotes and
    /// cancelled orders: ordered, whether or not it was paid.
    pub spent: BTreeMap<String, Decimal>,
    /// What was paid on those orders, less refunds, by currency.
    pub paid: BTreeMap<String, Decimal>,
    /// What is left to pay on those orders, by currency. Each order counts
    /// on its own, so one paid too much doesn't lower this.
    pub owed: BTreeMap<String, Decimal>,
    /// Orders being worked on: confirmed and not yet shipped or completed.
    pub open_orders: i64,
    /// The day of their latest order, leaving out quotes and cancelled
    /// orders; null with none.
    pub last_ordered_on: Option<NaiveDate>,
}

/// `POST /api/customers`, `PUT /api/customers/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewCustomer {
    /// For a business, who to deal with there; left empty, the business's
    /// name.
    pub name: String,
    /// A person unless given. Left out when changing a customer, the kind
    /// and company stay as they were.
    #[serde(default)]
    pub kind: Option<CustomerKind>,
    /// A business's name, needed for one; a person's is ignored.
    #[serde(default)]
    pub company: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    /// Only when adding a customer: their addresses, saved with them, or
    /// nothing at all if one is wrong. Left alone when changing one; an
    /// address is changed on its own.
    #[serde(default)]
    pub addresses: Vec<NewAddress>,
    /// Their tags, at most 20 of up to 40 characters, each once whatever
    /// its case. Left out, a change keeps the tags they have.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Whether they pay tax, and their tax ID. Left out, a change keeps
    /// them; a taxable customer keeps no exemption.
    #[serde(default)]
    pub tax: Option<crate::models::CustomerTax>,
    /// How many days they have to pay an invoice, 0 to 365. Left out, a
    /// change keeps it; null is your usual.
    #[serde(default, deserialize_with = "super::print::present")]
    #[schema(value_type = Option<i32>)]
    pub payment_days: Option<Option<i32>>,
}

/// A box or mailer orders are sent in: inches and ounces.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Package {
    pub id: Uuid,
    pub name: String,
    #[sqlx(try_from = "crate::db::Dec")]
    pub length_in: Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    pub width_in: Decimal,
    /// Null for a flat one, such as a mailer.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub height_in: Option<Decimal>,
    /// What it weighs empty.
    #[sqlx(try_from = "crate::db::Dec")]
    pub weight_oz: Decimal,
}

/// `POST /api/packages`, `PUT /api/packages/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewPackage {
    pub name: String,
    pub length_in: Decimal,
    pub width_in: Decimal,
    #[serde(default)]
    pub height_in: Option<Decimal>,
    #[serde(default)]
    pub weight_oz: Decimal,
}

/// `PUT /api/orders/parcels`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewParcels {
    /// At most 500.
    pub parcels: Vec<NewParcel>,
}

/// What one order is sent in. Each left out is cleared.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewParcel {
    pub order_id: Uuid,
    #[serde(default)]
    pub package_id: Option<Uuid>,
    /// With everything in it, in ounces.
    #[serde(default)]
    pub weight_oz: Option<Decimal>,
}

/// `POST /api/orders/import`: many orders at once, from one place.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ImportOrders {
    /// Where they came from, such as Shopify. An order with the same number
    /// from the same place is never added twice.
    pub source: String,
    /// At most 1000.
    pub orders: Vec<ImportOrder>,
    /// Only say what would happen: nothing is saved.
    #[serde(default)]
    pub check: bool,
}

/// One order to import.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ImportOrder {
    /// Its number where it came from.
    #[serde(default)]
    pub number: Option<String>,
    /// Who it's for, added unless they're there already, as for
    /// `POST /api/customers/import`. Their first address is where it ships.
    #[serde(default)]
    pub customer: Option<NewCustomer>,
    /// Confirmed unless given.
    #[serde(default)]
    pub status: Option<OrderStatus>,
    /// The day it was placed; today in UTC unless given.
    #[serde(default)]
    pub ordered_on: Option<NaiveDate>,
    /// True records a payment of all of it.
    #[serde(default)]
    pub paid: bool,
    /// The day it was paid; the day it was placed unless given.
    #[serde(default)]
    pub paid_on: Option<NaiveDate>,
    /// Your default currency unless given.
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub discount: Decimal,
    #[serde(default)]
    pub shipping: Decimal,
    /// Added on top of the prices.
    #[serde(default)]
    pub tax: Decimal,
    #[serde(default)]
    pub carrier: Option<String>,
    #[serde(default)]
    pub tracking: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// At least one.
    pub items: Vec<ImportItem>,
}

/// One item of an order to import.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ImportItem {
    pub description: String,
    #[serde(default = "one")]
    pub quantity: i32,
    /// The price of one.
    #[serde(default)]
    pub unit_price: Decimal,
    /// One of your products' SKUs also gives the item that product's model,
    /// filament and plates.
    #[serde(default)]
    pub sku: Option<String>,
}

/// What an import of orders did, or with `check` would do.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrdersImported {
    /// How many orders were added.
    pub created: usize,
    /// How many customers were added with them.
    pub new_customers: usize,
    /// The orders left out because they're there already.
    pub skipped: Vec<SkippedOrder>,
}

/// One an import left out.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SkippedOrder {
    /// Which one in the list, counting from 1.
    pub row: usize,
    /// Its number where it came from.
    pub number: String,
    /// The order it is here; null for one earlier in the same list.
    pub order_id: Option<Uuid>,
}

/// `POST /api/customers/import`: many customers at once.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ImportCustomers {
    /// At most 5000, each as when adding one.
    pub customers: Vec<NewCustomer>,
    /// Only say what would happen: nothing is saved.
    #[serde(default)]
    pub check: bool,
}

/// What an import of customers did, or with `check` would do.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CustomersImported {
    /// How many were added.
    pub created: usize,
    /// The ones left out because they're there already.
    pub skipped: Vec<SkippedCustomer>,
}

/// One an import left out.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SkippedCustomer {
    /// Which one in the list, counting from 1.
    pub row: usize,
    pub name: String,
    /// What is the same: `email`; without an email, `phone` (their name and
    /// phone); with neither, `name`.
    pub on: String,
    /// The customer they are; null for one earlier in the same list.
    pub customer_id: Option<Uuid>,
}

/// `GET /api/customers/{id}/export`: everything kept about a customer, to
/// give them when they ask.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CustomerData {
    pub exported_at: DateTime<Utc>,
    pub customer: Customer,
    /// Their orders in full: items, payments and prints, oldest first. What
    /// they cost you, and made you, is left out.
    pub orders: Vec<Order>,
    /// What happened to them and their orders, newest first.
    pub history: Vec<HistoryEntry>,
}

/// `GET /api/customers/matches`: what a customer being added or changed
/// has, to find others who may be them.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct CustomerMatchQuery {
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// A customer to leave out: the one being changed.
    pub except: Option<Uuid>,
}

/// `POST /api/customers/{id}/merge`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct MergeCustomer {
    /// The customer merged in, and then removed.
    pub from: Uuid,
}

/// `POST /api/customers/{id}/not-same`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NotSameCustomer {
    /// The customer they aren't.
    pub other: Uuid,
}

/// A customer who may be the same person.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CustomerMatch {
    pub customer: Customer,
    /// What's the same: `email`, `phone` or `name`, strongest first.
    pub on: Vec<String>,
}

/// One of a customer's addresses.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Address {
    pub id: Uuid,
    pub customer_id: Uuid,
    /// What it's called, such as Home or Work.
    pub label: String,
    /// Who it goes to, when not the customer.
    pub recipient: Option<String>,
    pub line1: String,
    pub line2: Option<String>,
    pub city: Option<String>,
    /// State, province or region.
    pub region: Option<String>,
    pub postal_code: Option<String>,
    /// The country as typed, or its name.
    pub country: Option<String>,
    /// The country's two-letter code (ISO 3166), such as US or GB; null for
    /// one typed before codes, or not known.
    pub country_code: Option<String>,
    /// Where the customer's orders ship by default: one of their addresses,
    /// the oldest until another is chosen.
    pub ships_default: bool,
    /// What their invoices are addressed to by default, chosen the same way.
    pub bills_default: bool,
}

/// `POST /api/customers/{id}/addresses`, `PUT .../addresses/{address_id}`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct NewAddress {
    pub label: String,
    pub recipient: Option<String>,
    pub line1: String,
    pub line2: Option<String>,
    pub city: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    pub country: Option<String>,
    /// Two letters, such as US. Left out, a change keeps the one it had;
    /// empty clears it.
    #[serde(default)]
    pub country_code: Option<String>,
    /// True makes it the address orders ship to by default, and the
    /// customer's other addresses no longer are; false unmarks it. Left out,
    /// it stays as it was.
    #[serde(default)]
    pub ships_default: Option<bool>,
    /// The same, for the address invoices are addressed to.
    #[serde(default)]
    pub bills_default: Option<bool>,
}

/// A print made for an order's item.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrderPrint {
    pub print_id: Uuid,
    pub name: String,
    /// When it finished; None while it waits to be printed.
    pub finished_at: Option<DateTime<Utc>>,
    pub failed: bool,
    /// How many of the item it made, or with several `plates` to a piece,
    /// how many plates.
    pub pieces: i32,
    /// The filament it took, in grams.
    pub grams: Decimal,
    /// The pieces the whole print made, when you set the print's pieces:
    /// those, or the pieces linked to orders if more.
    pub plate_pieces: Option<i32>,
    /// The objects Rollcall found on the print's plate, while its pieces
    /// aren't set: a hint to set them, which doesn't change the share.
    pub plate_objects: Option<i32>,
    /// This link's share of `grams`: its pieces out of all the print made.
    pub share_grams: Decimal,
    /// Pieces it made that are in no order and not in stock, for an item
    /// sold from a product.
    pub left_over: i32,
}

/// One line of an order.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrderLine {
    pub id: Uuid,
    pub description: String,
    /// Your own code for it, such as an Etsy listing's SKU.
    pub sku: Option<String>,
    /// The model from the library it is, if any.
    pub model_id: Option<Uuid>,
    pub model_name: Option<String>,
    /// The product option it was sold from, if any, and its product. The
    /// item keeps its own name, SKU and price.
    pub product_option_id: Option<Uuid>,
    pub product_id: Option<Uuid>,
    /// Whether it says which Etsy listing it was, so its product can be
    /// remembered for the listing's next orders.
    pub from_listing: bool,
    /// The product option remembered for its listing and options, if any.
    pub remembered_option_id: Option<Uuid>,
    /// The filament to print it in, if chosen.
    pub filament_id: Option<Uuid>,
    /// Brand, material and color, such as "Bambu Lab PLA Jade White".
    pub filament_name: Option<String>,
    pub color_hex: Option<String>,
    pub quantity: i32,
    pub unit_price: Decimal,
    pub notes: Option<String>,
    /// How many plates one piece is printed on, for a model sliced into
    /// several plates printed one at a time. Each counted print is a plate.
    pub plates: i32,
    /// Plates the linked prints made, leaving out failed ones and ones
    /// still waiting to be printed: the sum of their `pieces`.
    pub plates_printed: i32,
    /// Pieces printed: those whose every plate the linked prints made, and
    /// those marked by hand.
    pub printed: i32,
    /// Of `printed`, the pieces marked printed by hand rather than by a
    /// counted print.
    pub printed_by_hand: i32,
    /// Pieces of its product option in stock.
    pub in_stock: i32,
    /// Of `printed`, the pieces it took from stock.
    pub from_stock: i32,
    pub prints: Vec<OrderPrint>,
    /// Whether a worked-out tax covers it.
    pub taxable: bool,
    /// Its share of the discount and of the tax, while the order's tax is
    /// worked out from a rate.
    pub discount_share: Option<Decimal>,
    pub tax_amount: Option<Decimal>,
}

/// One change of an order's status.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct OrderEvent {
    pub status: OrderStatus,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// The deposit an order asks for before work starts. It's asked for, never
/// enforced: an unpaid one stops nothing.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Deposit {
    /// The percent of the order it is, when it's a percent.
    pub pct: Option<Decimal>,
    /// The amount it is, when it's an amount.
    pub fixed: Option<Decimal>,
    /// What it comes to, at most what the order does.
    pub amount: Decimal,
    /// What's left of it to pay: 0 once the payments cover it, and on a
    /// cancelled order.
    pub due: Decimal,
}

/// A deposit to ask for: one of the two.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct NewDeposit {
    /// A percent of what the order comes to, above 0 and at most 100.
    #[serde(default)]
    pub pct: Option<Decimal>,
    /// An amount, above 0.
    #[serde(default)]
    pub fixed: Option<Decimal>,
}

/// An order, with its items and what they came to.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Order {
    pub id: Uuid,
    /// 1, 2, 3 for each account: what the order is called, as "#12".
    pub number: i32,
    /// Its invoice's number: the shop's next, given the first time the
    /// order is past Quote (and not cancelled), and kept. Null for a quote.
    pub invoice_number: Option<i32>,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    /// The customer's address it ships to.
    pub address_id: Option<Uuid>,
    pub address: Option<Address>,
    /// The customer's address its invoice is addressed to, when not the one
    /// it ships to; null bills `address`.
    pub billing_address_id: Option<Uuid>,
    pub billing_address: Option<Address>,
    /// Who it's for, as the invoice shows them: the customer as they are
    /// now on a quote; once it's confirmed, as they were then.
    pub customer_details: CustomerDetails,
    pub status: OrderStatus,
    /// Where it came from, such as Etsy, and its number there.
    pub source: Option<String>,
    pub external_ref: Option<String>,
    pub currency: String,
    pub discount: Decimal,
    /// What the customer pays for shipping.
    pub shipping: Decimal,
    pub tax: Decimal,
    /// Tax already inside the prices, so not added to the total.
    pub tax_included: Decimal,
    pub tax_mode: crate::models::TaxMode,
    pub tax_collected_by: crate::models::TaxCollectedBy,
    /// The order's copy of its rate, or why it has no tax. Null for an order
    /// whose tax was only ever typed.
    pub tax_details: Option<crate::models::OrderTax>,
    /// The day it was placed, which sales and its invoice go by: an Etsy
    /// order's receipt day, otherwise the day it was made unless changed.
    pub ordered_on: NaiveDate,
    /// When the work is due.
    pub due_date: Option<NaiveDate>,
    /// When it's to be paid by, which its invoice says. Set as the order
    /// gets its invoice number, when the customer or the shop has a number
    /// of days to pay.
    pub payment_due_on: Option<NaiveDate>,
    /// The last day its prices hold while it's a quote, which the quote
    /// says. One past it can still be confirmed.
    pub valid_until: Option<NaiveDate>,
    /// The deposit it asks for; null for none.
    pub deposit: Option<Deposit>,
    pub delivery_method: DeliveryMethod,
    /// When the payments first covered the total; None while something is
    /// owed.
    pub paid_at: Option<DateTime<Utc>>,
    pub shipped_at: Option<DateTime<Utc>>,
    /// When it was archived, which hides it from the lists; null if it isn't.
    pub archived_at: Option<DateTime<Utc>>,
    pub carrier: Option<String>,
    pub tracking: Option<String>,
    /// The package size it's sent in, and what it weighs packed, in ounces.
    /// Set with `PUT /api/orders/parcels`.
    pub package_id: Option<Uuid>,
    pub weight_oz: Option<Decimal>,
    pub notes: Option<String>,
    /// Printed at the bottom of its invoice, in place of your usual note.
    pub invoice_note: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Moves on with every change: send it back with a `PUT` to have the
    /// save refused if the order changed since.
    pub version: i32,
    pub items: Vec<OrderLine>,
    /// The items' prices added up.
    pub subtotal: Decimal,
    /// subtotal - discount + shipping + tax.
    pub total: Decimal,
    /// The total without its tax, added or included.
    pub before_tax: Decimal,
    /// How many pieces the items ask for, and how many are printed.
    pub pieces: i32,
    pub printed: i32,
    /// The filament (in grams) the linked prints took.
    pub grams: Decimal,
    /// What the linked prints cost in filament and electricity, in the
    /// order's currency; None until a print is linked.
    pub cost: Option<Decimal>,
    /// What its payments cost to take: their fees added up, without the
    /// voided ones.
    pub fees: Decimal,
    /// What sending it cost you. None leaves the shipping charged out of
    /// `profit`; with one, the shipping counts and this comes off it.
    pub postage: Option<Decimal>,
    /// What else it cost, such as packaging.
    pub costs: Vec<OrderCost>,
    /// The minutes it took you, and what an hour of it counts for.
    pub labor_minutes: Option<i32>,
    pub labor_rate: Option<Decimal>,
    /// Whether `costs` and the time still follow the products of its items:
    /// worked out again when those change, until you set them yourself.
    pub costs_from_products: bool,
    /// What that time comes to; 0 without a rate.
    pub labor_cost: Decimal,
    /// subtotal - discount - cost - fees - costs - labor_cost: what the
    /// order makes, without tax. With `postage` set, the shipping charged is
    /// added and the postage taken off. None without a cost.
    pub profit: Option<Decimal>,
    /// Its status changes, oldest first. Only on `GET /api/orders/{id}`.
    pub events: Vec<OrderEvent>,
    /// The Stripe payment links made for it, oldest first. Only on
    /// `GET /api/orders/{id}`.
    pub stripe_links: Vec<StripeLink>,
    /// The last link made for its customer to accept the quote with, unless
    /// it was cancelled. Only on `GET /api/orders/{id}`.
    pub quote_link: Option<crate::models::QuoteLink>,
    /// When its customer accepted the quote through its last link.
    pub quote_accepted_at: Option<DateTime<Utc>>,
    /// What the customer paid toward it and was refunded, oldest first,
    /// voided ones included.
    pub payments: Vec<Payment>,
    /// The payments added up.
    pub amount_paid: Decimal,
    /// What its credit notes took back, oldest first.
    pub credits: Vec<Credit>,
    /// The credits' money added up.
    pub credited: Decimal,
    /// What the order comes to now: total - credited.
    pub net_total: Decimal,
    /// net_total - amount_paid: what is still owed (below 0 when overpaid).
    pub balance: Decimal,
}

/// Money paid toward an order, or a refund of some of it. Always positive.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Payment {
    pub id: Uuid,
    pub kind: PaymentKind,
    pub amount: Decimal,
    /// How: the name of one of your payment methods, or any text.
    pub method: Option<String>,
    pub paid_on: NaiveDate,
    pub note: Option<String>,
    /// When it was voided: it stays, but no longer counts.
    pub voided_at: Option<DateTime<Utc>>,
    /// Who voided it.
    pub voided_by: Option<String>,
    /// What was kept of it, such as by a card processor. None when nothing
    /// says.
    pub fee: Option<Decimal>,
}

/// Something an order cost besides its prints, such as packaging. What
/// sending it cost is its `postage`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct OrderCost {
    pub label: String,
    #[sqlx(try_from = "crate::db::Dec")]
    pub amount: Decimal,
}

/// `PUT /api/orders/{id}/costs`: all of them, in place of what was there.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SetOrderCosts {
    /// At most 20.
    #[serde(default)]
    pub costs: Vec<OrderCost>,
    /// What sending it cost you; null when it isn't known.
    pub postage: Option<Decimal>,
    /// The minutes it took you; null when it isn't counted.
    pub labor_minutes: Option<i32>,
    /// What an hour counts for, in the order's currency. Left out, the
    /// order keeps its own, or takes your usual one when it has none and is
    /// in your currency.
    pub labor_rate: Option<Decimal>,
}

/// `PUT /api/orders/{id}/payments/{payment_id}/fee`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SetPaymentFee {
    /// At most the payment; null when it isn't known.
    pub fee: Option<Decimal>,
}

/// `GET`, `PUT /api/orders/costs`: what the shop's orders cost to begin with.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShopCosts {
    /// What an hour of your time counts for, in your currency. None leaves
    /// your time out.
    pub labor_per_hour: Option<Decimal>,
}

/// A credit note: some of an order taken back, with its tax. Amounts are
/// positive.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Credit {
    pub id: Uuid,
    /// Its number in the shop's count of credit notes: CN-1, CN-2.
    pub number: i32,
    pub credited_on: NaiveDate,
    /// What of the prices and shipping comes back (tax inside it, when
    /// prices include tax).
    pub charged: Decimal,
    pub tax: Decimal,
    /// What the customer gets back: charged, with tax on top when it was
    /// added.
    pub money: Decimal,
    /// Of charged and tax, what was for shipping.
    pub shipping: Decimal,
    pub shipping_tax: Decimal,
    /// Whether its tax is an estimate (an order whose tax was typed).
    pub tax_estimated: bool,
    pub reason: Option<String>,
    pub note: Option<String>,
    /// The refund that paid it back; null when it wasn't.
    pub refund_id: Option<Uuid>,
    pub items: Vec<CreditItem>,
    /// Its tax by the order's rate's parts.
    pub taxes: Vec<CreditTax>,
    pub created_at: DateTime<Utc>,
}

/// How many of an item came back on a credit note.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CreditItem {
    pub item_id: Uuid,
    pub quantity: i32,
    pub charged: Decimal,
    pub tax: Decimal,
}

/// A part of a credit note's tax.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CreditTax {
    pub name: String,
    pub rate: Decimal,
    pub tax_amount: Decimal,
}

/// `POST /api/orders/{id}/credits`: one kind of credit at a time: `items`
/// and `shipping`, an `amount`, or `tax_only`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewCredit {
    /// Today in UTC unless given.
    #[serde(default)]
    pub credited_on: Option<NaiveDate>,
    /// Items coming back, and how many of each.
    #[serde(default)]
    pub items: Vec<NewCreditItem>,
    /// Whether the shipping comes back too (what is left of it).
    #[serde(default)]
    pub shipping: bool,
    /// Money back for no item in particular, tax included, split over what
    /// is left of the order.
    #[serde(default)]
    pub amount: Option<Decimal>,
    /// Only tax back, as for a certificate that came late.
    #[serde(default)]
    pub tax_only: Option<Decimal>,
    /// For an order whose tax was typed: how much of the credit is tax.
    /// Left out, its share of the order's tax, marked as an estimate.
    #[serde(default)]
    pub tax: Option<Decimal>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// Pay it back as a refund (at most what was paid). True unless sent.
    #[serde(default = "yes")]
    pub refund: bool,
    /// The refund's method.
    #[serde(default)]
    pub method: Option<String>,
}

/// An item coming back on a credit note.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewCreditItem {
    pub item_id: Uuid,
    pub quantity: i32,
}

/// `POST /api/orders/{id}/payments`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewPayment {
    /// A payment unless it says `refund`.
    #[serde(default)]
    pub kind: PaymentKind,
    pub amount: Decimal,
    pub method: Option<String>,
    /// Today in UTC unless given: send your own date, since the UTC one is
    /// already tomorrow in the evening in America.
    pub paid_on: Option<NaiveDate>,
    pub note: Option<String>,
    /// What was kept of it. Left out, it's worked out from the payment
    /// method of that name. A refund has none.
    pub fee: Option<Decimal>,
}

/// A way you take payment, listed on your invoices.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct PaymentMethod {
    pub id: Uuid,
    /// Such as Cash, Venmo or Card.
    pub name: String,
    /// What the customer needs to pay this way, such as a username.
    pub details: Option<String>,
    /// Where to pay this way online, an https address. `{amount}` in it
    /// stands for what's asked for and `{currency}` for the order's currency.
    pub link: Option<String>,
    /// Added when paying this way: a percent of the amount, plus a fixed
    /// amount in the order's currency.
    #[sqlx(try_from = "crate::db::Dec")]
    pub surcharge_pct: Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    pub surcharge_flat: Decimal,
    /// What being paid this way costs you: a percent of the payment, plus a
    /// fixed amount in the order's currency. Never on an invoice.
    #[sqlx(try_from = "crate::db::Dec")]
    pub fee_pct: Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    pub fee_flat: Decimal,
    /// Marked as the way you'd rather be paid.
    pub recommended: bool,
    /// Listed on invoices and quotes.
    pub on_invoices: bool,
}

/// `POST /api/payment-methods`, `PUT /api/payment-methods/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewPaymentMethod {
    pub name: String,
    pub details: Option<String>,
    /// Left out, a saved method keeps its own; empty takes it off.
    pub link: Option<String>,
    #[serde(default)]
    pub surcharge_pct: Decimal,
    #[serde(default)]
    pub surcharge_flat: Decimal,
    /// Left out, a saved method keeps its own.
    pub fee_pct: Option<Decimal>,
    pub fee_flat: Option<Decimal>,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default = "yes")]
    pub on_invoices: bool,
}

fn yes() -> bool {
    true
}

/// An order's line, as sent. With the `id` of one of the order's items it
/// changes that item; without one it's a new item.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewOrderLine {
    pub id: Option<Uuid>,
    pub description: String,
    pub model_id: Option<Uuid>,
    pub filament_id: Option<Uuid>,
    #[serde(default = "one")]
    pub quantity: i32,
    /// How many plates one piece is printed on, 1 to 100. Left out, a new
    /// item has 1 and one already saved keeps its own.
    #[serde(default)]
    pub plates: Option<i32>,
    #[serde(default)]
    pub unit_price: Decimal,
    pub notes: Option<String>,
    /// Whether a worked-out tax covers it. Left out, a new item is taxed and
    /// one already saved keeps its own.
    #[serde(default)]
    pub taxable: Option<bool>,
    /// Your own code for it, up to 100 characters. Left out, one already
    /// saved keeps its own; empty takes it away.
    #[serde(default)]
    pub sku: Option<String>,
    /// The product option it's sold from. Nothing else is filled in from it.
    /// Left out, one already saved keeps its own; null takes it away.
    #[serde(default, deserialize_with = "super::print::present")]
    #[schema(value_type = Option<Uuid>)]
    pub product_option_id: Option<Option<Uuid>>,
    /// True sells its listing's next orders from the same product option,
    /// for a saved item whose `from_listing` is true; false forgets that.
    /// Left out, nothing changes.
    #[serde(default)]
    pub remember_product: Option<bool>,
    /// The listing and options it was sold as where it came from, set by
    /// what brings orders in.
    #[serde(skip)]
    pub source_item: Option<String>,
}

fn one() -> i32 {
    1
}

/// `POST /api/orders`, `PUT /api/orders/{id}`. The items replace the
/// order's: ones left out are deleted.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewOrder {
    pub customer_id: Option<Uuid>,
    /// One of the customer's addresses.
    pub address_id: Option<Uuid>,
    /// Another of them that its invoice is addressed to; null, or left out,
    /// bills the one it ships to.
    #[serde(default)]
    pub billing_address_id: Option<Uuid>,
    /// A quote unless given.
    pub status: Option<OrderStatus>,
    pub source: Option<String>,
    pub external_ref: Option<String>,
    /// Your default currency unless given.
    pub currency: Option<String>,
    #[serde(default)]
    pub discount: Decimal,
    #[serde(default)]
    pub shipping: Decimal,
    /// Tax added on top, typed. Left out, a new order has none and a saved
    /// one keeps its own (see `tax_details`).
    #[serde(default)]
    pub tax: Option<Decimal>,
    /// How the tax is set; see `TaxChoice`.
    #[serde(default)]
    pub tax_details: Option<crate::models::TaxChoice>,
    /// The day it was placed. Left out, a new order has today in UTC and
    /// one already saved keeps its own.
    #[serde(default)]
    pub ordered_on: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    /// When it's to be paid by. Left out, one already saved keeps its own;
    /// null takes it away. An order getting its invoice number without one
    /// gets it from the days its customer, or else your shop, gives to pay.
    #[serde(default, deserialize_with = "super::print::present")]
    #[schema(value_type = Option<NaiveDate>)]
    pub payment_due_on: Option<Option<NaiveDate>>,
    /// The last day its prices hold as a quote. Left out, one already saved
    /// keeps its own; null takes it away.
    #[serde(default, deserialize_with = "super::print::present")]
    #[schema(value_type = Option<NaiveDate>)]
    pub valid_until: Option<Option<NaiveDate>>,
    /// The deposit to ask for. Left out, one already saved keeps its own;
    /// null takes it away.
    #[serde(default, deserialize_with = "super::print::present")]
    #[schema(value_type = Option<NewDeposit>)]
    pub deposit: Option<Option<NewDeposit>>,
    /// Left out, a new order ships and one already saved keeps its own.
    #[serde(default)]
    pub delivery_method: Option<DeliveryMethod>,
    /// True records a payment of what is still owed, dated `paid_on`. Leave
    /// it out (or false) to change nothing: payments are added and deleted
    /// under `/api/orders/{id}/payments`.
    #[serde(default)]
    pub paid: bool,
    /// The date of the payment `paid` records, in your own time zone. Today
    /// in UTC unless given.
    #[serde(default)]
    pub paid_on: Option<NaiveDate>,
    pub carrier: Option<String>,
    pub tracking: Option<String>,
    pub notes: Option<String>,
    /// In place of your usual invoice note.
    pub invoice_note: Option<String>,
    #[serde(default)]
    pub items: Vec<NewOrderLine>,
    /// The order's `version` this was made from. A `PUT` is refused with
    /// 409 when the order has changed since; left out, it isn't checked.
    #[serde(default)]
    pub version: Option<i32>,
}

/// One change in the Shop's history: who made it (an account, or `via`
/// what, such as Etsy), when, and each field changed as `[before, after]`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct HistoryEntry {
    pub at: DateTime<Utc>,
    pub actor_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub via: Option<String>,
    /// `order`, `payment` or `customer`.
    pub entity: String,
    pub entity_id: Uuid,
    /// The order it was about; null for a change to the customer itself.
    pub order_id: Option<Uuid>,
    /// `created`, `changed`, `status`, `deleted`, `emailed`, `reminded`, `told_shipped`, `told_pickup`, `print_linked`,
    /// `print_unlinked`, `printed_by_hand`, `stock_kept`, `stock_used` or
    /// `stock_returned`.
    pub action: String,
    #[schema(value_type = std::collections::HashMap<String, Vec<serde_json::Value>>)]
    pub changes: serde_json::Value,
}

/// Who an order is for: the customer's name, email, phone and the address
/// it ships to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CustomerDetails {
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<ShipTo>,
    /// The business, for one; the invoice leads with it.
    #[serde(default)]
    pub company: Option<String>,
    /// Where the invoice is addressed, when not `address`.
    #[serde(default)]
    pub billing: Option<ShipTo>,
    /// Their tax ID (EIN, VAT or GST number), for the invoice.
    #[serde(default)]
    pub tax_id: Option<String>,
    /// When they were copied onto the order; null while they follow the
    /// customer (a quote).
    pub copied_at: Option<DateTime<Utc>>,
}

/// The lines of an address an order ships to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShipTo {
    pub label: String,
    pub recipient: Option<String>,
    pub line1: String,
    pub line2: Option<String>,
    pub city: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    pub country: Option<String>,
    /// The country's two-letter code, when the address had one.
    #[serde(default)]
    pub country_code: Option<String>,
}

impl From<&Address> for ShipTo {
    fn from(a: &Address) -> Self {
        Self {
            label: a.label.clone(),
            recipient: a.recipient.clone(),
            line1: a.line1.clone(),
            line2: a.line2.clone(),
            city: a.city.clone(),
            region: a.region.clone(),
            postal_code: a.postal_code.clone(),
            country: a.country.clone(),
            country_code: a.country_code.clone(),
        }
    }
}

/// `POST /api/orders/{id}/status`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SetOrderStatus {
    pub status: OrderStatus,
    /// Kept with the change in the order's history.
    pub note: Option<String>,
    /// Only with `shipped`: the carrier it went with. Left out, kept;
    /// blank, cleared.
    #[serde(default)]
    pub carrier: Option<String>,
    /// Only with `shipped`: its tracking number. Left out, kept; blank,
    /// cleared.
    #[serde(default)]
    pub tracking: Option<String>,
    /// Only with `shipped`: what its label cost you, in the order's
    /// currency. An order that has a `postage` keeps the one it has.
    #[serde(default)]
    pub postage: Option<Decimal>,
}

/// `PUT /api/orders/{id}/items/{item_id}/printed`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct MarkPrinted {
    /// Pieces of the item printed without a print counted toward it.
    pub pieces: i32,
}

/// `POST /api/orders/{id}/items/{item_id}/prints`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct LinkOrderPrint {
    pub print_id: Uuid,
    /// How many of the item it made, or with several plates to a piece, how
    /// many plates: 1 unless given.
    #[serde(default = "one")]
    pub pieces: i32,
}

/// A finished print that looks made for open orders: what counting it
/// would count, to do with one press.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrintSuggestion {
    pub print_id: Uuid,
    pub print_name: String,
    pub finished_at: Option<DateTime<Utc>>,
    pub model_id: Uuid,
    /// The pieces it made: the print's, its queue entry's pieces a copy,
    /// or 1.
    pub pieces: i32,
    /// The order items it would count toward, its queue entry's first,
    /// then the others due first.
    pub parts: Vec<SuggestedPart>,
}

/// Pieces of a print to count toward one order item.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SuggestedPart {
    pub order_id: Uuid,
    pub number: i32,
    pub customer_name: Option<String>,
    pub item_id: Uuid,
    pub description: String,
    /// How many of the item, or with several plates to a piece, plates.
    pub pieces: i32,
    /// Once it's counted: pieces the print made beyond its orders, which
    /// can be kept as stock of the item's product.
    pub left_over: i32,
}

/// `PUT /api/orders/print-suggestions/{print_id}/not-for-order`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NotForOrder {
    pub not_for_order: bool,
}

/// `GET /api/orders`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct OrderFilter {
    /// Statuses, comma-separated, such as `confirmed,printing`.
    pub status: Option<String>,
    pub customer_id: Option<Uuid>,
    /// Words in the number, customer, items, source or its number there.
    pub q: Option<String>,
    /// Only the orders of one tab of the Orders page.
    #[param(inline)]
    pub view: Option<OrderView>,
    /// `number` when left out.
    #[param(inline)]
    pub sort: Option<OrderSort>,
    /// How many a page holds, at most 500. Left out with no cursor, every
    /// order that matches.
    pub limit: Option<i64>,
}

/// The tabs of the Orders page: the stages of the work, money owed, and
/// the rest. An order owed money is `unpaid` whatever its status, and stays
/// off `done` until it's paid; quotes and cancelled orders aren't owed
/// anything. An archived order is only in `archived`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderView {
    /// Confirmed.
    ToPrint,
    /// Printing or assembling.
    Printing,
    /// Ready, or waiting for pickup or delivery.
    ToSend,
    Unpaid,
    Quotes,
    /// Shipped or completed, and paid.
    Done,
    Cancelled,
    All,
    Archived,
    /// Still being made, waiting to reach the customer, or unpaid.
    Open,
}

/// How the order list is sorted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderSort {
    /// By due date, those without one last.
    Due,
    /// The latest made first.
    Newest,
    /// The highest number first.
    #[default]
    Number,
    /// By customer, those without one last.
    Customer,
}

/// `GET /api/orders/board`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct OrderBoardQuery {
    /// Only this customer's orders.
    pub customer_id: Option<Uuid>,
    /// Today where you are, to tell what's late; in UTC when left out.
    pub today: Option<NaiveDate>,
}

/// What the Orders page's tabs and tiles count, over every order.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct OrderBoard {
    /// Every order, archived ones too.
    pub orders: i64,
    pub views: OrderViewCounts,
    /// Pieces the open orders still need printed.
    pub to_print_pieces: i64,
    /// Orders past their due date and not yet with the customer.
    pub late: i64,
}

/// How many orders each tab has.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct OrderViewCounts {
    pub to_print: i64,
    pub printing: i64,
    pub to_send: i64,
    pub unpaid: i64,
    pub quotes: i64,
    pub done: i64,
    pub cancelled: i64,
    pub all: i64,
    pub archived: i64,
    pub open: i64,
}

/// An item sold before, to suggest for a new one.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ItemSuggestion {
    pub description: String,
    /// Its price the last time.
    pub unit_price: Decimal,
}

/// `GET`, `PUT /api/orders/invoice`: what your invoices and quotes carry.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct InvoiceSettings {
    /// Your business's name, at the top.
    pub business_name: Option<String>,
    /// Under the name: an address, an email, a website.
    pub business_details: Option<String>,
    /// A small image as a `data:image/...;base64,` URL (PNG, JPEG, WebP or
    /// GIF), at most 500 KB.
    pub logo: Option<String>,
    /// At the bottom of every invoice and quote, unless the order has a
    /// note of its own.
    pub note: Option<String>,
    /// How many days a customer has to pay, 0 to 365, unless they have
    /// their own. Null leaves the date off your invoices.
    pub payment_days: Option<i32>,
}

/// `GET`, `PUT /api/orders/email`: how invoices and quotes are emailed to
/// customers. In the subjects and messages, `{number}`, `{order}`,
/// `{customer}`, `{business}`, `{total}`, `{due}`, `{deposit}`, `{pay_by}`,
/// `{carrier}` and `{tracking}` are filled in when one is written.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct InvoiceEmailSettings {
    /// Where customers' replies go, such as your own address.
    pub reply_to: Option<String>,
    /// The subject an email starts with.
    pub subject: Option<String>,
    /// The message above the invoice.
    pub message: Option<String>,
    /// The subject a payment reminder starts with.
    pub reminder_subject: Option<String>,
    /// The message a payment reminder starts with.
    pub reminder_message: Option<String>,
    /// The subject of the email that says an order has shipped.
    pub shipped_subject: Option<String>,
    /// The message that says an order has shipped.
    pub shipped_message: Option<String>,
    /// The subject of the email that says an order is ready to pick up.
    pub pickup_subject: Option<String>,
    /// The message that says an order is ready to pick up.
    pub pickup_message: Option<String>,
    /// The server has a mail server to send with (read only).
    #[serde(default)]
    #[sqlx(default)]
    pub server_ready: bool,
    /// The address emails are sent from, set by an admin (read only).
    #[serde(default)]
    #[sqlx(default)]
    pub sent_from: Option<String>,
}

/// What an email to a customer is about, which the order's history says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EmailKind {
    /// Its invoice, or its quote.
    #[default]
    Invoice,
    /// What's left to pay.
    Reminder,
    /// It has shipped.
    Shipped,
    /// It's ready to pick up.
    Pickup,
}

/// `POST /api/orders/{id}/email`: an email about an order to its customer,
/// such as its invoice or quote, as a PDF file the browser made.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct EmailInvoice {
    pub to: String,
    pub subject: String,
    /// The email's message.
    pub text: String,
    /// The invoice as a PDF, in base64, at most 5 MB. Left out, the email
    /// goes without it.
    pub pdf: Option<String>,
    /// The PDF's file name, such as `Invoice 12.pdf`.
    pub pdf_name: Option<String>,
    /// What it's about; the invoice or quote unless given. A reminder is
    /// for an order with something left to pay, `shipped` for one that has
    /// shipped and `pickup` for one that's ready for pickup. The last two
    /// aren't for orders from Etsy, which tells its buyers itself.
    #[serde(default)]
    pub kind: EmailKind,
}

/// A copy of an invoice or quote PDF given out, emailed or downloaded.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct OrderDocument {
    pub id: Uuid,
    /// `invoice`, or `quote` for an order still at Quote.
    pub kind: String,
    /// The order's number when it was given out.
    pub number: i32,
    /// Its size in bytes.
    pub size: i64,
    /// Who it was emailed to, or null when it was downloaded or put behind a
    /// link.
    pub sent_to: Option<String>,
    /// Whether it's what a link for the customer shows.
    pub for_link: bool,
    /// Who gave it out.
    pub actor_name: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `POST /api/orders/{id}/documents`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct KeepDocument {
    /// The PDF, in base64, at most 5 MB.
    pub pdf: String,
}

/// `GET`, `PUT /api/orders/settings`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OrderSettings {
    /// Whether Orders shows in the menu for this account.
    pub enabled: bool,
}

/// `GET /api/orders/etsy`: your Etsy app and shop, and how reading its
/// orders last went. The shared secret and the tokens are never sent.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct EtsyStatus {
    /// The app's keystring (its API key), once saved.
    pub keystring: Option<String>,
    /// Whether the app's shared secret is saved.
    pub has_secret: bool,
    /// Whether Rollcall is signed in to your shop.
    pub connected: bool,
    pub shop_id: Option<String>,
    pub shop_name: Option<String>,
    /// New orders are read every 15 minutes.
    pub auto_sync: bool,
    /// When the orders were last read.
    pub synced_at: Option<DateTime<Utc>>,
    /// Why the last read failed, if it did.
    pub last_error: Option<String>,
    /// What Etsy keeps of each new order besides the card processing fee,
    /// which is read from Etsy: a percent of it before tax.
    pub fee_pct: Decimal,
    /// The same for each item sold, in the order's currency.
    pub fee_item: Decimal,
}

/// `PUT /api/orders/etsy`: your Etsy app's keystring and shared secret,
/// from etsy.com/developers/your-apps.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveEtsy {
    pub keystring: String,
    /// Leave out to keep the saved one.
    pub shared_secret: Option<String>,
    #[serde(default = "yes")]
    pub auto_sync: bool,
    /// The percent of each new order Etsy keeps besides its card processing
    /// fee. Leave out to keep the saved one.
    #[serde(default)]
    pub fee_pct: Option<Decimal>,
    /// What it keeps for each item sold. Leave out to keep the saved one.
    #[serde(default)]
    pub fee_item: Option<Decimal>,
}

/// `POST /api/orders/etsy/connect`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct EtsyConnect {
    /// The address Etsy sends you back to: the callback URL registered for
    /// your app, exactly as it is there.
    pub redirect_uri: String,
}

/// Where to send the browser to sign in to Etsy.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EtsyConnectUrl {
    pub url: String,
}

/// `POST /api/orders/etsy/callback`: what Etsy sent back.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct EtsyCallback {
    pub code: String,
    pub state: String,
}

/// `POST /api/orders/etsy/sync`: what reading the orders changed.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct EtsySync {
    /// New orders.
    pub added: u32,
    /// Orders that moved on (shipped or cancelled on Etsy).
    pub updated: u32,
    pub status: EtsyStatus,
}

/// `GET /api/orders/woocommerce`: your WooCommerce store, and how reading
/// its orders last went. The key's secret is never sent.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct WooStatus {
    pub store_url: Option<String>,
    /// What the store calls itself.
    pub store_name: Option<String>,
    /// The end of the consumer key, to tell which one it is.
    pub key_ending: Option<String>,
    /// Whether the store and its key are saved.
    pub connected: bool,
    /// New orders are read every 15 minutes.
    pub auto_sync: bool,
    /// When the orders were last read.
    pub synced_at: Option<DateTime<Utc>>,
    /// Why the last read failed, if it did.
    pub last_error: Option<String>,
}

/// `PUT /api/orders/woocommerce`: your store's address and a REST API key
/// of it with Read permission.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveWoo {
    /// Such as `https://shop.example.com`. It has to be https.
    pub store_url: String,
    /// Leave out to keep the saved one, for the same store.
    #[serde(default)]
    pub consumer_key: Option<String>,
    /// Leave out to keep the saved one, for the same store and key.
    #[serde(default)]
    pub consumer_secret: Option<String>,
    #[serde(default = "yes")]
    pub auto_sync: bool,
}

/// `POST /api/orders/woocommerce/sync`: what reading the orders changed.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct WooSync {
    /// New orders.
    pub added: u32,
    /// Orders that moved on (paid, completed or cancelled at the store).
    pub updated: u32,
    pub status: WooStatus,
}

/// `GET /api/orders/stripe`: the Stripe key payment links are made with. The
/// key itself is never sent.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct StripeStatus {
    /// Whether a key is saved.
    pub connected: bool,
    /// Whether it takes real money. False for a test key.
    pub live: bool,
    /// The end of the key, to tell which one it is.
    pub key_ending: Option<String>,
    /// How many links can still be paid, or have a payment on its way.
    pub open_links: i64,
    /// When Stripe was last asked about them.
    pub checked_at: Option<DateTime<Utc>>,
    /// Why that failed, if it did.
    pub last_error: Option<String>,
}

/// `PUT /api/orders/stripe`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveStripe {
    /// A restricted key, which starts with `rk_live_` or `rk_test_`.
    pub secret_key: String,
}

/// What a payment link asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StripeAsks {
    /// All that's left to pay.
    Balance,
    /// What's left of the deposit.
    Deposit,
}

crate::text_enum!(StripeAsks { Balance => "balance", Deposit => "deposit" });

/// Where a payment link is up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StripeLinkState {
    /// It can be paid.
    Open,
    /// What it asks for is no longer what's due, so it's being closed.
    Closing,
    /// Paid by a way that takes days, such as a bank debit: the money isn't
    /// in yet.
    Processing,
    Paid,
    Closed,
}

crate::text_enum!(StripeLinkState {
    Open => "open", Closing => "closing", Processing => "processing", Paid => "paid",
    Closed => "closed"
});

/// A Stripe payment link made for an order.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct StripeLink {
    pub id: Uuid,
    /// Where the customer pays; null once it can't be paid.
    pub url: Option<String>,
    pub amount: Decimal,
    pub currency: String,
    pub asks: StripeAsks,
    /// False for one made with a test key, which takes no real money.
    pub live: bool,
    pub state: StripeLinkState,
    /// The payment it made on the order.
    pub payment_id: Option<Uuid>,
    /// What was given back of it at Stripe. That isn't recorded on the order
    /// by itself.
    pub refunded: Option<Decimal>,
    /// Whether the customer disputes the payment.
    pub disputed: bool,
    /// What you need to look into, if anything.
    pub problem: Option<String>,
    pub created_at: DateTime<Utc>,
    pub paid_at: Option<DateTime<Utc>>,
}

/// `POST /api/orders/{id}/stripe-link`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct NewStripeLink {
    /// Left out, a quote's deposit while one is due, else the balance.
    #[serde(default)]
    pub asks: Option<StripeAsks>,
}

/// Why an order's item isn't in the filament the order needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UncountedReason {
    NoModel,
    /// Its model has no sliced 3MF, so nothing says how many grams.
    NotSliced,
    NoFilament,
}

/// An item whose filament can't be worked out.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UncountedItem {
    pub order_item_id: Uuid,
    pub description: String,
    pub reason: UncountedReason,
}

/// A filament an order still needs, in grams.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FilamentNeed {
    pub filament_id: Uuid,
    pub name: String,
    pub color_hex: Option<String>,
    /// For the pieces still to print.
    pub needed_g: Decimal,
    /// On the shop's spools not used up.
    pub on_hand_g: Decimal,
    /// What the shop's other confirmed and printing orders still need.
    pub other_orders_g: Decimal,
    /// How much more all of them need than there is, or 0.
    pub short_g: Decimal,
}

/// `GET /api/orders/{id}/filament`.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct OrderFilament {
    pub filaments: Vec<FilamentNeed>,
    /// Items left out, and why.
    pub uncounted: Vec<UncountedItem>,
    /// A model here prints in more filaments than its item's one, and the
    /// others aren't counted.
    pub more_colors: bool,
}
