//! Orders and customers: what you sell, who to, what printing it cost and
//! where each order is up to.

use crate::{
    db::{Db, Dec, OptDec, Query, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        Address, Customer, CustomerData, CustomerDetails, CustomerKind, CustomerMatch,
        CustomerMatchQuery, DeliveryMethod, EmailInvoice, HistoryEntry, InvoiceEmailSettings,
        InvoiceSettings, LinkOrderPrint, MarkPrinted, NewAddress, NewCustomer, NewOrder,
        NewOrderLine, NewPayment, NewPaymentMethod, Order, OrderFilter, OrderLine, OrderPrint,
        OrderSettings, OrderStatus, Payment, PaymentKind, PaymentMethod, ShipTo,
    },
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// The most items one order holds.
const MAX_ITEMS: usize = 200;
/// The most a price, discount, shipping or tax can be.
const MAX_MONEY: Decimal = Decimal::from_parts(1_000_000_000, 0, 0, false, 0);
/// The most pieces of one item.
pub(crate) const MAX_QUANTITY: i32 = 100_000;

/// Trimmed, or None when blank; an error past `max` characters.
pub(super) fn text(v: Option<&str>, what: &str, max: usize) -> AppResult<Option<String>> {
    let Some(v) = v.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > max {
        return Err(AppError::BadRequest(format!(
            "{what} is at most {max} characters"
        )));
    }
    Ok(Some(v.to_string()))
}

pub(super) fn money(v: Decimal, what: &str) -> AppResult<Decimal> {
    let v = v.round_dp(2);
    if v < Decimal::ZERO || v > MAX_MONEY {
        return Err(AppError::BadRequest(format!("{what} is 0 to {MAX_MONEY}")));
    }
    Ok(v)
}

/// `$first, $first+1, â€¦`: placeholders for `n` values.
pub(super) fn marks(first: usize, n: usize) -> String {
    let marks: Vec<String> = (first..first + n).map(|i| format!("${i}")).collect();
    marks.join(", ")
}

/// A query about `me`'s orders (`$1`): `{ORDERS}` in it becomes the test
/// that an order, as `o`, is one of `only`, or nothing when that's empty,
/// for every order. Binds them all.
pub(super) fn orders_query(sql: &str, me: Uuid, only: &[Uuid]) -> Query {
    let these = if only.is_empty() {
        "1 = 1".to_string()
    } else {
        format!("o.id IN ({})", marks(2, only.len()))
    };
    only.iter()
        .fold(q(sql.replace("{ORDERS}", &these)).bind(me), |query, id| {
            query.bind(*id)
        })
}

mod costs;
mod credits;
mod csv_files;
mod customers;
mod details;
mod documents;
mod duplicate;
mod history;
mod import;
mod invoice_numbers;
mod lists;
mod members;
mod order_tax;
mod parcels;
mod payments;
mod products;
mod promised;
mod quote_links;
mod read;
mod settings;
mod stock;
mod suggestions;
mod tax;
mod tax_report;
mod write;

pub(crate) use costs::cents;
pub use costs::{set_costs, set_shop_costs, shop_costs};
pub use credits::add_credit;
pub use csv_files::{orders_csv, payments_csv};
pub use customers::*;
pub use details::refresh_details;
pub use documents::{
    FOLDER as DOCUMENTS_FOLDER, file as document_file, keep_download, list as documents,
};
pub use duplicate::duplicate;
pub use history::{By, customer_history, order_history};
pub use import::{import_customers, import_orders};
pub(crate) use invoice_numbers::number_missing;
pub use lists::*;
pub use members::*;
pub use parcels::*;
pub use payments::*;
pub use products::*;
pub use promised::{filament, promised};
pub use quote_links::{
    accept_quote, cancel_quote_link, customer_quote, customer_quote_pdf, make_quote_link,
    quote_links_on, set_quote_links,
};
pub use read::*;
pub use settings::*;
pub use stock::{keep_leftover, return_stock, set_stock, use_stock};
pub use suggestions::*;
pub use tax::*;
pub use tax_report::tax_report;
pub use write::*;
