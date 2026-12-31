use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What a shop sells: one model, how it's printed, and its options.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Product {
    pub id: Uuid,
    pub name: String,
    pub model_id: Option<Uuid>,
    pub model_name: Option<String>,
    /// How many plates one piece is printed on.
    pub plates: i32,
    /// How many pieces one plate makes.
    pub pieces_per_plate: i32,
    /// What its prices are in, as a three-letter code.
    pub currency: String,
    /// What packing one piece costs you, in its currency.
    pub packaging: Option<Decimal>,
    /// The minutes of your time one piece takes.
    pub labor_minutes: Option<Decimal>,
    /// What one piece weighs, in ounces.
    pub weight_oz: Option<Decimal>,
    pub notes: Option<String>,
    /// Left out of the lists and pickers.
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// The orders with one of its options, quotes and cancelled ones too.
    /// With any, it's archived rather than deleted.
    pub order_count: i64,
    /// One more with each change.
    pub version: i32,
    /// At least one, in order.
    pub options: Vec<ProductOption>,
}

/// One way a product is sold, such as a color.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ProductOption {
    pub id: Uuid,
    /// None only on a product with one option.
    pub name: Option<String>,
    /// Your own code for it, used once in the shop.
    pub sku: Option<String>,
    pub filament_id: Option<Uuid>,
    pub filament_name: Option<String>,
    pub color_hex: Option<String>,
    /// For one piece.
    pub price: Decimal,
    /// Prices for more at once, the fewest first.
    pub quantity_prices: Vec<QuantityPrice>,
    /// Pieces made and not in an order.
    pub stock: i32,
}

/// `PUT /api/products/{id}/options/{option_id}/stock`, and how many an
/// order's item takes with `POST /api/orders/{id}/items/{item_id}/stock`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct StockPieces {
    pub pieces: i32,
}

/// The price of each piece from so many on, such as 4 each from 10.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct QuantityPrice {
    /// 2 or more.
    pub from: i32,
    pub price: Decimal,
}

/// `POST /api/products`, `PUT /api/products/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewProduct {
    pub name: String,
    #[serde(default)]
    pub model_id: Option<Uuid>,
    #[serde(default = "one")]
    pub plates: i32,
    /// More than 1 only when a piece is printed on one plate.
    #[serde(default = "one")]
    pub pieces_per_plate: i32,
    /// Left out, a new product's is your default, and a saved one keeps its
    /// own.
    #[serde(default)]
    pub currency: Option<String>,
    /// What packing one piece costs you. A new order starts from it.
    #[serde(default)]
    pub packaging: Option<Decimal>,
    /// The minutes of your time one piece takes, such as 2.5. A new order
    /// starts from them.
    #[serde(default)]
    pub labor_minutes: Option<Decimal>,
    /// What one piece weighs, in ounces.
    #[serde(default)]
    pub weight_oz: Option<Decimal>,
    #[serde(default)]
    pub notes: Option<String>,
    /// The version these changes were made from: refused with 409 if the
    /// product changed since. Left out, it's saved whatever happened.
    #[serde(default)]
    pub version: Option<i32>,
    /// One to 100. On a saved product, one with its `id` keeps it, and one
    /// left out is deleted.
    pub options: Vec<NewProductOption>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewProductOption {
    #[serde(default)]
    pub id: Option<Uuid>,
    /// Needed when there's more than one, each different.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sku: Option<String>,
    #[serde(default)]
    pub filament_id: Option<Uuid>,
    pub price: Decimal,
    #[serde(default)]
    pub quantity_prices: Vec<QuantityPrice>,
}

fn one() -> i32 {
    1
}
