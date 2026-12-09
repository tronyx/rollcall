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
    /// Printed and ready to ship or be picked up.
    Ready,
    Shipped,
    /// Delivered or picked up: nothing left to do.
    Completed,
    Cancelled,
}

crate::text_enum!(OrderStatus {
    Quote => "quote", Confirmed => "confirmed", Printing => "printing", Ready => "ready",
    Shipped => "shipped", Completed => "completed", Cancelled => "cancelled"
});

/// Someone you sell to.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Customer {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Where to ship to, as you'd write it on a label.
    pub address: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Their orders, quotes and cancelled ones included.
    pub order_count: i64,
    /// What their orders came to, by currency, leaving out quotes and
    /// cancelled orders.
    pub spent: BTreeMap<String, Decimal>,
}

/// `POST /api/customers`, `PUT /api/customers/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewCustomer {
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

/// A print made for an order's item.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrderPrint {
    pub print_id: Uuid,
    pub name: String,
    /// When it finished; None while it waits to be printed.
    pub finished_at: Option<DateTime<Utc>>,
    pub failed: bool,
    /// How many of the item it made.
    pub pieces: i32,
    /// The filament it took, in grams.
    pub grams: Decimal,
}

/// One line of an order.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OrderLine {
    pub id: Uuid,
    pub description: String,
    /// The model from the library it is, if any.
    pub model_id: Option<Uuid>,
    pub model_name: Option<String>,
    /// The filament to print it in, if chosen.
    pub filament_id: Option<Uuid>,
    /// Brand, material and color, such as "Bambu Lab PLA Jade White".
    pub filament_name: Option<String>,
    pub color_hex: Option<String>,
    pub quantity: i32,
    pub unit_price: Decimal,
    pub notes: Option<String>,
    /// Pieces the linked prints made, leaving out failed ones and ones
    /// still waiting to be printed.
    pub printed: i32,
    pub prints: Vec<OrderPrint>,
}

/// One change of an order's status.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct OrderEvent {
    pub status: OrderStatus,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// An order, with its items and what they came to.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Order {
    pub id: Uuid,
    /// 1, 2, 3 for each account: what the order is called, as "#12".
    pub number: i32,
    pub customer_id: Option<Uuid>,
    pub customer_name: Option<String>,
    pub status: OrderStatus,
    /// Where it came from, such as Etsy, and its number there.
    pub source: Option<String>,
    pub external_ref: Option<String>,
    pub currency: String,
    pub discount: Decimal,
    /// What the customer pays for shipping.
    pub shipping: Decimal,
    pub tax: Decimal,
    pub due_date: Option<NaiveDate>,
    /// When it was paid; None while unpaid.
    pub paid_at: Option<DateTime<Utc>>,
    pub shipped_at: Option<DateTime<Utc>>,
    pub carrier: Option<String>,
    pub tracking: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub items: Vec<OrderLine>,
    /// The items' prices added up.
    pub subtotal: Decimal,
    /// subtotal - discount + shipping + tax.
    pub total: Decimal,
    /// How many pieces the items ask for, and how many are printed.
    pub pieces: i32,
    pub printed: i32,
    /// The filament (in grams) the linked prints took.
    pub grams: Decimal,
    /// What the linked prints cost in filament and electricity, in the
    /// order's currency; None until a print is linked.
    pub cost: Option<Decimal>,
    /// subtotal - discount - cost: what the order makes before shipping
    /// and tax, which pass through. None without a cost.
    pub profit: Option<Decimal>,
    /// Its status changes, oldest first. Only on `GET /api/orders/{id}`.
    pub events: Vec<OrderEvent>,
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
    #[serde(default)]
    pub unit_price: Decimal,
    pub notes: Option<String>,
}

fn one() -> i32 {
    1
}

/// `POST /api/orders`, `PUT /api/orders/{id}`. The items replace the
/// order's: ones left out are deleted.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewOrder {
    pub customer_id: Option<Uuid>,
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
    #[serde(default)]
    pub tax: Decimal,
    pub due_date: Option<NaiveDate>,
    /// Whether it's paid: it keeps the time it was first marked paid.
    #[serde(default)]
    pub paid: bool,
    pub carrier: Option<String>,
    pub tracking: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub items: Vec<NewOrderLine>,
}

/// `POST /api/orders/{id}/status`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SetOrderStatus {
    pub status: OrderStatus,
    /// Kept with the change in the order's history.
    pub note: Option<String>,
}

/// `POST /api/orders/{id}/items/{item_id}/prints`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct LinkOrderPrint {
    pub print_id: Uuid,
    /// How many of the item it made: 1 unless given.
    #[serde(default = "one")]
    pub pieces: i32,
}

/// `GET /api/orders`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct OrderFilter {
    /// Statuses, comma-separated, such as `confirmed,printing`.
    pub status: Option<String>,
    pub customer_id: Option<Uuid>,
    /// Words in the number, customer, items, source or its number there.
    pub q: Option<String>,
}

/// `GET`, `PUT /api/orders/settings`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OrderSettings {
    /// Whether Orders shows in the menu for this account.
    pub enabled: bool,
}
