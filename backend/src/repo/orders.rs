//! Orders and customers: what you sell, who to, what printing it cost and
//! where each order is up to.

use crate::{
    db::{Db, Dec, OptDec, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        Address, Customer, EmailInvoice, InvoiceEmailSettings, InvoiceSettings, LinkOrderPrint,
        MarkPrinted, NewAddress, NewCustomer, NewOrder, NewOrderLine, NewPayment, NewPaymentMethod,
        Order, OrderFilter, OrderLine, OrderPrint, OrderSettings, OrderStatus, Payment,
        PaymentMethod,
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
const MAX_QUANTITY: i32 = 100_000;

// -----------------------------------------------------------------------------
// Settings
// -----------------------------------------------------------------------------

pub async fn settings(pool: &Db, me: Uuid) -> AppResult<OrderSettings> {
    let enabled: Option<bool> = pool
        .scalar_opt(q("SELECT orders_enabled FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(OrderSettings {
        enabled: enabled.unwrap_or(false),
    })
}

pub async fn set_settings(pool: &Db, me: Uuid, input: &OrderSettings) -> AppResult<OrderSettings> {
    pool.run(
        q("UPDATE user_settings SET orders_enabled = $2, updated_at = $3 WHERE user_id = $1")
            .bind(me)
            .bind(input.enabled)
            .bind(now()),
    )
    .await?;
    settings(pool, me).await
}

/// The most a logo's `data:` URL can be.
const MAX_LOGO: usize = 500 * 1024;

pub async fn invoice_settings(pool: &Db, me: Uuid) -> AppResult<InvoiceSettings> {
    Ok(pool
        .opt(
            q("SELECT invoice_business_name AS business_name, \
                        invoice_business_details AS business_details, \
                        invoice_logo AS logo, invoice_note AS note \
                 FROM user_settings WHERE user_id = $1")
            .bind(me),
        )
        .await?
        .unwrap_or_default())
}

/// A `data:` URL of a picture a browser shows, or an error.
fn logo(v: Option<&str>) -> AppResult<Option<String>> {
    let Some(v) = v.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.len() > MAX_LOGO {
        return Err(AppError::BadRequest(
            "the logo is at most 500 KB; try a smaller picture".into(),
        ));
    }
    let ok = ["png", "jpeg", "webp", "gif"]
        .iter()
        .any(|t| v.starts_with(&format!("data:image/{t};base64,")));
    let body = v.split_once(',').map(|(_, b)| b).unwrap_or_default();
    if !ok
        || body.is_empty()
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(AppError::BadRequest(
            "the logo is a PNG, JPEG, WebP or GIF picture".into(),
        ));
    }
    Ok(Some(v.to_string()))
}

pub async fn set_invoice_settings(
    pool: &Db,
    me: Uuid,
    input: &InvoiceSettings,
) -> AppResult<InvoiceSettings> {
    let name = text(input.business_name.as_deref(), "the business name", 200)?;
    let details = text(
        input.business_details.as_deref(),
        "the business details",
        1000,
    )?;
    let note = text(input.note.as_deref(), "the invoice note", 2000)?;
    let logo = logo(input.logo.as_deref())?;
    pool.run(
        q(
            "UPDATE user_settings SET invoice_business_name = $2, invoice_business_details = $3, \
             invoice_logo = $4, invoice_note = $5, updated_at = $6 WHERE user_id = $1",
        )
        .bind(me)
        .bind(name)
        .bind(details)
        .bind(logo)
        .bind(note)
        .bind(now()),
    )
    .await?;
    invoice_settings(pool, me).await
}

/// The most an emailed invoice's PDF can be.
pub(crate) const MAX_PDF: usize = 5 * 1024 * 1024;

/// The most invoice emails a member sends in an hour. Each goes out through
/// the admin's mail account, so a member's mistake (or a stolen token) can't
/// send it more than this.
const MEMBER_EMAILS_PER_HOUR: u32 = 20;

static MEMBER_EMAILS: std::sync::LazyLock<crate::ratelimit::Limiter<Uuid>> =
    std::sync::LazyLock::new(|| {
        crate::ratelimit::Limiter::new(
            MEMBER_EMAILS_PER_HOUR,
            std::time::Duration::from_secs(60 * 60),
        )
    });

pub async fn email_settings(pool: &Db, me: Uuid) -> AppResult<InvoiceEmailSettings> {
    let mut s: InvoiceEmailSettings = pool
        .opt(
            q(
                "SELECT invoice_reply_to AS reply_to, invoice_email_subject AS subject, \
                        invoice_email_message AS message \
                 FROM user_settings WHERE user_id = $1",
            )
            .bind(me),
        )
        .await?
        .unwrap_or_default();
    let server = crate::repo::notifications::server(pool).await?;
    s.server_ready = crate::mail::ready(&server);
    s.sent_from = server.smtp_from.filter(|f| !f.is_empty());
    Ok(s)
}

pub async fn set_email_settings(
    pool: &Db,
    me: Uuid,
    input: &InvoiceEmailSettings,
) -> AppResult<InvoiceEmailSettings> {
    let reply_to = text(input.reply_to.as_deref(), "the reply-to address", 320)?;
    if let Some(r) = &reply_to {
        crate::mail::address(r, "Replies go to").map_err(AppError::BadRequest)?;
    }
    let subject = text(input.subject.as_deref(), "the subject", 300)?;
    let message = text(input.message.as_deref(), "the message", 5000)?;
    pool.run(
        q(
            "UPDATE user_settings SET invoice_reply_to = $2, invoice_email_subject = $3, \
             invoice_email_message = $4, updated_at = $5 WHERE user_id = $1",
        )
        .bind(me)
        .bind(reply_to)
        .bind(subject)
        .bind(message)
        .bind(now()),
    )
    .await?;
    email_settings(pool, me).await
}

/// Emails an order's invoice (or quote) and notes it in the order's history.
/// It goes out through the admin's mail account, so a member sends only to
/// the order's customer, at most [`MEMBER_EMAILS_PER_HOUR`] an hour, and
/// isn't shown the mail server's details when it fails; an admin may send
/// it anywhere.
pub async fn email(
    pool: &Db,
    me: Uuid,
    admin: bool,
    id: Uuid,
    input: &EmailInvoice,
) -> AppResult<Order> {
    if !settings(pool, me).await?.enabled {
        return Err(AppError::NotFound("order"));
    }
    let order = get(pool, me, id).await?;
    let to = crate::mail::address(&input.to, "To").map_err(AppError::BadRequest)?;
    if !admin {
        let saved: Option<String> = match order.customer_id {
            Some(c) => {
                pool.scalar_opt(
                    q("SELECT coalesce(email, '') FROM customers WHERE id = $1 AND owner_id = $2")
                        .bind(c)
                        .bind(me),
                )
                .await?
            }
            None => None,
        };
        let Some(saved) = saved.filter(|e| !e.trim().is_empty()) else {
            return Err(AppError::BadRequest(
                "the order's customer has no email address: add one to the customer first".into(),
            ));
        };
        if !saved.trim().eq_ignore_ascii_case(to.email.as_ref()) {
            return Err(AppError::BadRequest(format!(
                "an invoice goes to the order's customer, {}: change their address on the \
                 customer to send it somewhere else",
                saved.trim()
            )));
        }
    }
    let subject = text(Some(&input.subject), "the subject", 300)?
        .ok_or_else(|| AppError::BadRequest("give the email a subject".into()))?;
    if input.text.len() > 100 * 1024 {
        return Err(AppError::BadRequest("the email's text is too long".into()));
    }
    let what = if order.status == OrderStatus::Quote {
        "Quote"
    } else {
        "Invoice"
    };
    let mut files = Vec::new();
    if let Some(pdf) = input.pdf.as_deref().filter(|p| !p.is_empty()) {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(pdf.trim())
            .ok()
            .filter(|b| b.starts_with(b"%PDF-"))
            .ok_or_else(|| AppError::BadRequest("the attachment isn't a PDF".into()))?;
        if bytes.len() > MAX_PDF {
            return Err(AppError::BadRequest("the PDF is at most 5 MB".into()));
        }
        let name: String = input
            .pdf_name
            .as_deref()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | '"'))
            .take(100)
            .collect();
        let name = match name.trim() {
            "" => format!("{what} {}.pdf", order.number),
            n if n.to_lowercase().ends_with(".pdf") => n.to_string(),
            n => format!("{n}.pdf"),
        };
        files.push((name, bytes, "application/pdf".to_string()));
    }
    let server = crate::repo::notifications::server(pool).await?;
    if !crate::mail::ready(&server) {
        return Err(AppError::Unavailable(
            "There's no mail server yet: an admin sets one under Settings › Email.".into(),
        ));
    }
    let brand = invoice_settings(pool, me).await?;
    let mine = email_settings(pool, me).await?;
    if !admin && let Err(wait) = MEMBER_EMAILS.take(me, std::time::Instant::now()) {
        return Err(AppError::TooMany(format!(
            "You've sent {MEMBER_EMAILS_PER_HOUR} emails in the last hour. Try again in {} minutes.",
            wait.as_secs().div_ceil(60).max(1)
        )));
    }
    crate::mail::send(
        &server,
        crate::mail::Mail {
            to: to.to_string(),
            subject,
            text: input.text.clone(),
            reply_to: mine.reply_to,
            from_name: brand.business_name,
            files,
        },
    )
    .await
    .map_err(|e| {
        if admin {
            AppError::Unavailable(format!("The email didn't go through: {e}."))
        } else {
            // The reason names the admin's mail server and account.
            tracing::warn!(user = %me, "an invoice email didn't go through: {e}");
            AppError::Unavailable(
                "The email didn't go through. An admin can see why with Send a test email \
                 under Settings › Email."
                    .into(),
            )
        }
    })?;
    let mut tx = pool.begin().await?;
    record_status(
        &mut tx,
        id,
        order.status,
        Some(format!("{what} emailed to {}", to.email)),
        now(),
    )
    .await?;
    tx.commit().await?;
    get(pool, me, id).await
}

// -----------------------------------------------------------------------------
// Customers
// -----------------------------------------------------------------------------

/// Trimmed, or None when blank; an error past `max` characters.
fn text(v: Option<&str>, what: &str, max: usize) -> AppResult<Option<String>> {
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

#[derive(sqlx::FromRow)]
struct CustomerRow {
    id: Uuid,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
    created_at: DateTime<Utc>,
}

const CUSTOMER_COLUMNS: &str = "id, name, email, phone, notes, created_at";

/// Yours, by name, with how many orders each has and what they came to.
pub async fn customers(pool: &Db, me: Uuid) -> AppResult<Vec<Customer>> {
    let rows: Vec<CustomerRow> = pool
        .all(
            q(format!(
                "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE owner_id = $1 \
                 ORDER BY lower(name), id"
            ))
            .bind(me),
        )
        .await?;
    with_orders(pool, me, None, rows).await
}

pub async fn customer(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Customer> {
    let row: CustomerRow = pool
        .opt(
            q(format!(
                "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE owner_id = $1 AND id = $2"
            ))
            .bind(me)
            .bind(id),
        )
        .await?
        .ok_or(AppError::NotFound("customer"))?;
    Ok(with_orders(pool, me, Some(id), vec![row]).await?.remove(0))
}

/// What a customer's order adds to their count and spending: only its
/// total, not its items and prints, so a customer reads quickly however
/// many orders there are.
#[derive(sqlx::FromRow)]
struct OrderTotal {
    customer_id: Uuid,
    currency: String,
    status: OrderStatus,
    #[sqlx(try_from = "OptDec")]
    items: Option<Decimal>,
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
}

/// The customers with their addresses, order count and spending; `one`
/// when `rows` is that one customer, so only theirs are read.
async fn with_orders(
    pool: &Db,
    me: Uuid,
    one: Option<Uuid>,
    rows: Vec<CustomerRow>,
) -> AppResult<Vec<Customer>> {
    let totals: Vec<OrderTotal> = pool
        .all(
            q(r#"
        SELECT o.customer_id, o.currency,
               o.status,
               (SELECT sum(i.quantity * i.unit_price) FROM order_items i
                WHERE i.order_id = o.id) AS items,
               o.discount, o.shipping, o.tax
        FROM orders o
        WHERE o.owner_id = $1 AND o.customer_id IS NOT NULL
          AND ($2 IS NULL OR o.customer_id = $2)
        "#)
            .bind(me)
            .bind(one),
        )
        .await?;
    let mut addresses: HashMap<Uuid, Vec<Address>> = HashMap::new();
    for a in addresses_of(pool, me, one, None).await? {
        addresses.entry(a.customer_id).or_default().push(a);
    }
    let mut count: HashMap<Uuid, i64> = HashMap::new();
    let mut spent: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    for o in totals {
        *count.entry(o.customer_id).or_default() += 1;
        if !matches!(o.status, OrderStatus::Quote | OrderStatus::Cancelled) {
            // As an order's own total: the items, less the discount, plus
            // shipping and tax.
            *spent
                .entry(o.customer_id)
                .or_default()
                .entry(o.currency)
                .or_default() += o.items.unwrap_or_default() - o.discount + o.shipping + o.tax;
        }
    }
    Ok(rows
        .into_iter()
        .map(|r| Customer {
            order_count: count.get(&r.id).copied().unwrap_or(0),
            spent: spent.remove(&r.id).unwrap_or_default(),
            id: r.id,
            name: r.name,
            email: r.email,
            phone: r.phone,
            addresses: addresses.remove(&r.id).unwrap_or_default(),
            notes: r.notes,
            created_at: r.created_at,
        })
        .collect())
}

struct CleanCustomer {
    name: String,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
}

fn clean_customer(input: &NewCustomer) -> AppResult<CleanCustomer> {
    let name = text(Some(&input.name), "a name", 200)?
        .ok_or_else(|| AppError::BadRequest("a customer needs a name".into()))?;
    Ok(CleanCustomer {
        name,
        email: text(input.email.as_deref(), "an email address", 320)?,
        phone: text(input.phone.as_deref(), "a phone number", 100)?,
        notes: text(input.notes.as_deref(), "notes", 5000)?,
    })
}

pub async fn create_customer(pool: &Db, me: Uuid, input: &NewCustomer) -> AppResult<Customer> {
    let c = clean_customer(input)?;
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO customers (id, owner_id, name, email, phone, notes, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
        "#)
        .bind(id)
        .bind(me)
        .bind(c.name)
        .bind(c.email)
        .bind(c.phone)
        .bind(c.notes)
        .bind(now()),
    )
    .await?;
    customer(pool, me, id).await
}

pub async fn update_customer(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &NewCustomer,
) -> AppResult<Customer> {
    let c = clean_customer(input)?;
    // Checked first: MySQL counts a row set to what it was as unchanged.
    customer(pool, me, id).await?;
    pool.run(
        q(r#"
        UPDATE customers SET name = $3, email = $4, phone = $5, notes = $6, updated_at = $7
        WHERE id = $1 AND owner_id = $2
        "#)
        .bind(id)
        .bind(me)
        .bind(c.name)
        .bind(c.email)
        .bind(c.phone)
        .bind(c.notes)
        .bind(now()),
    )
    .await?;
    customer(pool, me, id).await
}

/// Their orders stay, without a customer.
pub async fn delete_customer(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    tx.run(
        q("UPDATE orders SET customer_id = NULL WHERE customer_id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?;
    let n = tx
        .run(
            q("DELETE FROM customers WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("customer"));
    }
    tx.commit().await?;
    Ok(())
}

// -----------------------------------------------------------------------------
// Addresses
// -----------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct AddressRow {
    id: Uuid,
    customer_id: Uuid,
    label: String,
    recipient: Option<String>,
    line1: String,
    line2: Option<String>,
    city: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    country: Option<String>,
}

impl From<AddressRow> for Address {
    fn from(r: AddressRow) -> Self {
        Address {
            id: r.id,
            customer_id: r.customer_id,
            label: r.label,
            recipient: r.recipient,
            line1: r.line1,
            line2: r.line2,
            city: r.city,
            region: r.region,
            postal_code: r.postal_code,
            country: r.country,
        }
    }
}

/// Your customers' addresses, oldest first: all of them, or one
/// customer's, or the one an order ships to.
async fn addresses_of(
    pool: &Db,
    me: Uuid,
    customer: Option<Uuid>,
    order: Option<Uuid>,
) -> AppResult<Vec<Address>> {
    let rows: Vec<AddressRow> = pool
        .all(
            q(r#"
        SELECT a.id, a.customer_id, a.label, a.recipient, a.line1, a.line2, a.city, a.region,
               a.postal_code, a.country
        FROM customer_addresses a
        JOIN customers c ON c.id = a.customer_id
        WHERE c.owner_id = $1
          AND ($2 IS NULL OR a.customer_id = $2)
          AND ($3 IS NULL OR a.id = (SELECT address_id FROM orders WHERE id = $3))
        ORDER BY a.created_at, a.id
        "#)
            .bind(me)
            .bind(customer)
            .bind(order),
        )
        .await?;
    Ok(rows.into_iter().map(Address::from).collect())
}

struct CleanAddress {
    label: String,
    recipient: Option<String>,
    line1: String,
    line2: Option<String>,
    city: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    country: Option<String>,
}

fn clean_address(input: &NewAddress) -> AppResult<CleanAddress> {
    Ok(CleanAddress {
        label: text(Some(&input.label), "its name", 100)?
            .ok_or_else(|| AppError::BadRequest("an address needs a name, such as Home".into()))?,
        recipient: text(input.recipient.as_deref(), "who it goes to", 200)?,
        line1: text(Some(&input.line1), "the street address", 1000)?
            .ok_or_else(|| AppError::BadRequest("an address needs a street address".into()))?,
        line2: text(input.line2.as_deref(), "the second line", 300)?,
        city: text(input.city.as_deref(), "the city", 200)?,
        region: text(input.region.as_deref(), "the state or region", 200)?,
        postal_code: text(input.postal_code.as_deref(), "the postal code", 40)?,
        country: text(input.country.as_deref(), "the country", 100)?,
    })
}

/// Adds an address to one of your customers; returns the customer.
pub async fn add_address(
    pool: &Db,
    me: Uuid,
    customer_id: Uuid,
    input: &NewAddress,
) -> AppResult<Customer> {
    let a = clean_address(input)?;
    customer(pool, me, customer_id).await?;
    pool.run(
        q(r#"
        INSERT INTO customer_addresses (id, customer_id, label, recipient, line1, line2, city,
                                        region, postal_code, country, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        "#)
        .bind(new_id())
        .bind(customer_id)
        .bind(a.label)
        .bind(a.recipient)
        .bind(a.line1)
        .bind(a.line2)
        .bind(a.city)
        .bind(a.region)
        .bind(a.postal_code)
        .bind(a.country)
        .bind(now()),
    )
    .await?;
    customer(pool, me, customer_id).await
}

/// Whether the address is one of your customer's.
async fn address_of(pool: &Db, me: Uuid, customer_id: Uuid, id: Uuid) -> AppResult<()> {
    let found: Option<Uuid> = pool
        .scalar_opt(
            q(r#"
            SELECT a.id FROM customer_addresses a JOIN customers c ON c.id = a.customer_id
            WHERE a.id = $1 AND a.customer_id = $2 AND c.owner_id = $3
            "#)
            .bind(id)
            .bind(customer_id)
            .bind(me),
        )
        .await?;
    found.map(|_| ()).ok_or(AppError::NotFound("address"))
}

pub async fn update_address(
    pool: &Db,
    me: Uuid,
    customer_id: Uuid,
    id: Uuid,
    input: &NewAddress,
) -> AppResult<Customer> {
    let a = clean_address(input)?;
    address_of(pool, me, customer_id, id).await?;
    pool.run(
        q(r#"
        UPDATE customer_addresses SET label = $2, recipient = $3, line1 = $4, line2 = $5,
                                      city = $6, region = $7, postal_code = $8, country = $9
        WHERE id = $1
        "#)
        .bind(id)
        .bind(a.label)
        .bind(a.recipient)
        .bind(a.line1)
        .bind(a.line2)
        .bind(a.city)
        .bind(a.region)
        .bind(a.postal_code)
        .bind(a.country),
    )
    .await?;
    customer(pool, me, customer_id).await
}

/// Orders that shipped to it keep their customer, without an address.
pub async fn delete_address(
    pool: &Db,
    me: Uuid,
    customer_id: Uuid,
    id: Uuid,
) -> AppResult<Customer> {
    address_of(pool, me, customer_id, id).await?;
    let mut tx = pool.begin().await?;
    tx.run(q("UPDATE orders SET address_id = NULL WHERE address_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM customer_addresses WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    customer(pool, me, customer_id).await
}

// -----------------------------------------------------------------------------
// Reading orders
// -----------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct OrderRow {
    id: Uuid,
    number: i32,
    customer_id: Option<Uuid>,
    customer_name: Option<String>,
    address_id: Option<Uuid>,
    status: OrderStatus,
    source: Option<String>,
    external_ref: Option<String>,
    currency: String,
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
    due_date: Option<NaiveDate>,
    paid_at: Option<DateTime<Utc>>,
    shipped_at: Option<DateTime<Utc>>,
    carrier: Option<String>,
    tracking: Option<String>,
    notes: Option<String>,
    invoice_note: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    id: Uuid,
    order_id: Uuid,
    description: String,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    filament_id: Option<Uuid>,
    brand_name: Option<String>,
    material_code: Option<String>,
    color_name: Option<String>,
    color_hex: Option<String>,
    quantity: i32,
    #[sqlx(try_from = "Dec")]
    unit_price: Decimal,
    notes: Option<String>,
    printed_by_hand: i32,
}

#[derive(sqlx::FromRow)]
struct LinkRow {
    item_id: Uuid,
    print_id: Uuid,
    pieces: i32,
    name: String,
    finished_at: Option<DateTime<Utc>>,
    awaiting_print: bool,
    outcome: String,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
}

#[derive(sqlx::FromRow)]
struct PaymentRow {
    order_id: Uuid,
    id: Uuid,
    #[sqlx(try_from = "Dec")]
    amount: Decimal,
    method: Option<String>,
    paid_on: NaiveDate,
    note: Option<String>,
}

impl PaymentRow {
    fn split(self) -> (Uuid, Payment) {
        (
            self.order_id,
            Payment {
                id: self.id,
                amount: self.amount,
                method: self.method,
                paid_on: self.paid_on,
                note: self.note,
            },
        )
    }
}

/// What one print cost, in one currency.
#[derive(sqlx::FromRow)]
struct PrintCost {
    print_id: Uuid,
    currency: Option<String>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct PowerCost {
    id: Uuid,
    #[sqlx(try_from = "OptDec")]
    power_cost: Option<Decimal>,
    power_currency: Option<String>,
}

/// The statuses in a `status=a,b` filter; None for every status.
fn statuses(raw: Option<&str>) -> AppResult<Option<Vec<OrderStatus>>> {
    let wanted: Vec<&str> = raw
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    wanted
        .into_iter()
        .map(|s| s.parse::<OrderStatus>().map_err(AppError::BadRequest))
        .collect::<AppResult<Vec<_>>>()
        .map(Some)
}

/// Your orders, newest first; `only` one of them.
async fn load(pool: &Db, me: Uuid, only: Option<Uuid>, f: &OrderFilter) -> AppResult<Vec<Order>> {
    let wanted = statuses(f.status.as_deref())?;
    let rows: Vec<OrderRow> = pool
        .all(
            q(r#"
        SELECT o.id, o.number, o.customer_id, c.name AS customer_name, o.address_id, o.status,
               o.source,
               o.external_ref, o.currency, o.discount, o.shipping, o.tax, o.due_date, o.paid_at,
               o.shipped_at, o.carrier, o.tracking, o.notes, o.invoice_note, o.created_at,
               o.updated_at
        FROM orders o
        LEFT JOIN customers c ON c.id = o.customer_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2)
          AND ($3 IS NULL OR o.customer_id = $3)
        ORDER BY o.number DESC
        "#)
            .bind(me)
            .bind(only)
            .bind(f.customer_id),
        )
        .await?;
    let rows: Vec<OrderRow> = rows
        .into_iter()
        .filter(|r| wanted.as_ref().is_none_or(|w| w.contains(&r.status)))
        .collect();
    if rows.is_empty() {
        return Ok(vec![]);
    }

    let items: Vec<ItemRow> = pool
        .all(
            q(r#"
        SELECT i.id, i.order_id, i.description, i.model_id, md.name AS model_name, i.filament_id,
               b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex,
               i.quantity, i.unit_price, i.notes, i.printed_by_hand
        FROM order_items i
        JOIN orders o ON o.id = i.order_id
        LEFT JOIN models md ON md.id = i.model_id
        LEFT JOIN filaments f ON f.id = i.filament_id
        LEFT JOIN brands b ON b.id = f.brand_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2)
        ORDER BY i.sort_order, i.id
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    let links: Vec<LinkRow> = pool
        .all(
            q(r#"
        SELECT l.item_id, l.print_id, l.pieces, p.name, p.finished_at, p.awaiting_print, p.outcome,
               coalesce((SELECT sum(ps.grams) FROM print_slots ps
                         WHERE ps.print_id = p.id AND ps.status = 'logged'), 0) AS grams
        FROM order_item_prints l
        JOIN order_items i ON i.id = l.item_id
        JOIN orders o ON o.id = i.order_id
        JOIN prints p ON p.id = l.print_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2)
        ORDER BY p.created_at, p.id
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    let costs: Vec<PrintCost> = pool
        .all(
            q(r#"
        SELECT ps.print_id, ps.currency, sum(ps.cost) AS cost
        FROM print_slots ps
        WHERE ps.status = 'logged' AND ps.print_id IN (
            SELECT l.print_id FROM order_item_prints l
            JOIN order_items i ON i.id = l.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2))
        GROUP BY ps.print_id, ps.currency
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    // How many pieces each print made, over every item it's counted toward
    // (in any order), so an order is charged only its share of a plate
    // that made pieces for several.
    #[derive(sqlx::FromRow)]
    struct Share {
        print_id: Uuid,
        #[sqlx(try_from = "Dec")]
        pieces: Decimal,
    }
    let shares: Vec<Share> = pool
        .all(
            q(r#"
        SELECT l.print_id, sum(l.pieces) AS pieces FROM order_item_prints l
        WHERE l.print_id IN (
            SELECT l2.print_id FROM order_item_prints l2
            JOIN order_items i ON i.id = l2.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2))
        GROUP BY l.print_id
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    let all_pieces: HashMap<Uuid, Decimal> =
        shares.into_iter().map(|s| (s.print_id, s.pieces)).collect();
    let power: Vec<PowerCost> = pool
        .all(
            q(r#"
        SELECT p.id, p.power_cost, p.power_currency FROM prints p
        WHERE p.id IN (
            SELECT l.print_id FROM order_item_prints l
            JOIN order_items i ON i.id = l.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2))
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;

    // What each print cost, by currency.
    let mut print_cost: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    let currency_of = |c: Option<&str>| {
        c.map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or("USD")
            .to_string()
    };
    for c in costs {
        if let Some(cost) = c.cost {
            *print_cost
                .entry(c.print_id)
                .or_default()
                .entry(currency_of(c.currency.as_deref()))
                .or_default() += cost;
        }
    }
    for p in power {
        if let Some(cost) = p.power_cost {
            *print_cost
                .entry(p.id)
                .or_default()
                .entry(currency_of(p.power_currency.as_deref()))
                .or_default() += cost;
        }
    }

    let mut links_by_item: HashMap<Uuid, Vec<LinkRow>> = HashMap::new();
    for l in links {
        links_by_item.entry(l.item_id).or_default().push(l);
    }
    let mut items_by_order: HashMap<Uuid, Vec<ItemRow>> = HashMap::new();
    for i in items {
        items_by_order.entry(i.order_id).or_default().push(i);
    }

    let mut payments_by_order: HashMap<Uuid, Vec<Payment>> = HashMap::new();
    for (order_id, p) in pool
        .all::<PaymentRow>(
            q(r#"
        SELECT p.order_id, p.id, p.amount, p.method, p.paid_on, p.note
        FROM order_payments p
        JOIN orders o ON o.id = p.order_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2)
        ORDER BY p.paid_on, p.created_at, p.id
        "#)
            .bind(me)
            .bind(only),
        )
        .await?
        .into_iter()
        .map(PaymentRow::split)
    {
        payments_by_order.entry(order_id).or_default().push(p);
    }

    let addresses: HashMap<Uuid, Address> = addresses_of(pool, me, f.customer_id, only)
        .await?
        .into_iter()
        .map(|a| (a.id, a))
        .collect();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let mut subtotal = Decimal::ZERO;
        let mut pieces = 0;
        let mut printed_all = 0;
        // The pieces each print made for this order, and its grams.
        let mut made_here: BTreeMap<Uuid, (Decimal, Decimal)> = BTreeMap::new();
        let mut order_items = Vec::new();
        for i in items_by_order.remove(&r.id).unwrap_or_default() {
            let mut prints = Vec::new();
            let mut printed = i.printed_by_hand;
            for l in links_by_item.remove(&i.id).unwrap_or_default() {
                let failed = l.outcome == "failed";
                if !failed && !l.awaiting_print {
                    printed += l.pieces;
                }
                let here = made_here
                    .entry(l.print_id)
                    .or_insert((Decimal::ZERO, l.grams));
                here.0 += Decimal::from(l.pieces);
                prints.push(OrderPrint {
                    print_id: l.print_id,
                    name: l.name,
                    finished_at: l.finished_at,
                    failed,
                    pieces: l.pieces,
                    grams: l.grams.round_dp(1),
                });
            }
            subtotal += i.unit_price * Decimal::from(i.quantity);
            pieces += i.quantity;
            printed_all += printed.min(i.quantity);
            let filament_name = match (&i.brand_name, &i.material_code, &i.color_name) {
                (Some(b), Some(m), Some(c)) => Some(format!("{b} {m} {c}")),
                _ => None,
            };
            order_items.push(OrderLine {
                id: i.id,
                description: i.description,
                model_id: i.model_id,
                model_name: i.model_name,
                filament_id: i.filament_id,
                filament_name,
                color_hex: i.color_hex,
                quantity: i.quantity,
                unit_price: i.unit_price,
                notes: i.notes,
                printed,
                printed_by_hand: i.printed_by_hand,
                prints,
            });
        }
        // Each print's grams and cost, in the share of its pieces made for
        // this order. A print whose cost is in another currency leaves the
        // order's cost unknown rather than quietly short.
        let mut grams = Decimal::ZERO;
        let mut cost: Option<Decimal> = None;
        let mut cost_known = true;
        for (print_id, (here, print_grams)) in &made_here {
            let all = all_pieces
                .get(print_id)
                .copied()
                .unwrap_or(*here)
                .max(*here);
            let share = if all > Decimal::ZERO {
                *here / all
            } else {
                Decimal::ONE
            };
            grams += print_grams * share;
            let costs = print_cost.get(print_id);
            match costs.and_then(|c| c.get(r.currency.trim())) {
                Some(c) => cost = Some(cost.unwrap_or_default() + c * share),
                None if costs.is_some_and(|c| !c.is_empty()) => cost_known = false,
                None => cost = Some(cost.unwrap_or_default()),
            }
        }
        let cost = cost.filter(|_| cost_known).map(|c| c.round_dp(2));
        let total = subtotal - r.discount + r.shipping + r.tax;
        let payments = payments_by_order.remove(&r.id).unwrap_or_default();
        let amount_paid: Decimal = payments.iter().map(|p| p.amount).sum();
        out.push(Order {
            profit: cost.map(|c| subtotal - r.discount - c),
            id: r.id,
            number: r.number,
            customer_id: r.customer_id,
            customer_name: r.customer_name,
            address: r.address_id.and_then(|a| addresses.get(&a).cloned()),
            address_id: r.address_id,
            status: r.status,
            source: r.source,
            external_ref: r.external_ref,
            currency: r.currency.trim().to_string(),
            discount: r.discount,
            shipping: r.shipping,
            tax: r.tax,
            due_date: r.due_date,
            paid_at: r.paid_at,
            shipped_at: r.shipped_at,
            carrier: r.carrier,
            tracking: r.tracking,
            notes: r.notes,
            invoice_note: r.invoice_note,
            created_at: r.created_at,
            updated_at: r.updated_at,
            items: order_items,
            subtotal,
            total,
            pieces,
            printed: printed_all,
            grams: grams.round_dp(1),
            cost,
            events: vec![],
            balance: total - amount_paid,
            amount_paid,
            payments,
        });
    }

    if let Some(words) = f.q.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        out.retain(|o| {
            let mut hay = format!(
                "{} {} {} {} {}",
                o.customer_name.as_deref().unwrap_or(""),
                o.source.as_deref().unwrap_or(""),
                o.external_ref.as_deref().unwrap_or(""),
                o.notes.as_deref().unwrap_or(""),
                o.tracking.as_deref().unwrap_or(""),
            );
            for i in &o.items {
                hay.push(' ');
                hay.push_str(&i.description);
            }
            let hay = hay.to_lowercase();
            // `#12` is order 12, and only that one.
            words.iter().all(|w| match w.strip_prefix('#') {
                Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
                    n.trim_start_matches('0') == o.number.to_string()
                }
                _ => hay.contains(w.as_str()),
            })
        });
    }
    Ok(out)
}

pub async fn list(pool: &Db, me: Uuid, f: &OrderFilter) -> AppResult<Vec<Order>> {
    load(pool, me, None, f).await
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Order> {
    let mut order = load(pool, me, Some(id), &OrderFilter::default())
        .await?
        .pop()
        .ok_or(AppError::NotFound("order"))?;
    order.events = pool
        .all(
            q(
                "SELECT status, note, created_at FROM order_events WHERE order_id = $1 \
               ORDER BY created_at, id",
            )
            .bind(id),
        )
        .await?;
    Ok(order)
}

// -----------------------------------------------------------------------------
// Changing orders
// -----------------------------------------------------------------------------

fn money(v: Decimal, what: &str) -> AppResult<Decimal> {
    let v = v.round_dp(2);
    if v < Decimal::ZERO || v > MAX_MONEY {
        return Err(AppError::BadRequest(format!("{what} is 0 to {MAX_MONEY}")));
    }
    Ok(v)
}

struct CleanItem {
    id: Option<Uuid>,
    description: String,
    model_id: Option<Uuid>,
    filament_id: Option<Uuid>,
    quantity: i32,
    unit_price: Decimal,
    notes: Option<String>,
}

fn clean_item(i: &NewOrderLine) -> AppResult<CleanItem> {
    let description = text(Some(&i.description), "an item's description", 500)?
        .ok_or_else(|| AppError::BadRequest("each item needs a description".into()))?;
    if !(1..=MAX_QUANTITY).contains(&i.quantity) {
        return Err(AppError::BadRequest(format!(
            "an item's quantity is 1 to {MAX_QUANTITY}"
        )));
    }
    Ok(CleanItem {
        id: i.id,
        description,
        model_id: i.model_id,
        filament_id: i.filament_id,
        quantity: i.quantity,
        unit_price: money(i.unit_price, "an item's price")?,
        notes: text(i.notes.as_deref(), "an item's notes", 2000)?,
    })
}

/// Fails unless `id` is a row of yours in `table`.
async fn yours(tx: &mut Tx, table: &str, me: Uuid, id: Uuid, what: &'static str) -> AppResult<()> {
    let found: Option<Uuid> = tx
        .scalar_opt(
            q(format!(
                "SELECT id FROM {table} WHERE id = $1 AND owner_id = $2"
            ))
            .bind(id)
            .bind(me),
        )
        .await?;
    if found.is_none() {
        return Err(AppError::BadRequest(format!("no such {what}")));
    }
    Ok(())
}

async fn default_currency(tx: &mut Tx, me: Uuid) -> AppResult<String> {
    let c: Option<String> = tx
        .scalar_opt(q("SELECT default_currency FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(c.map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "USD".into()))
}

fn currency(c: &str) -> AppResult<String> {
    let c = c.trim().to_uppercase();
    if c.len() != 3 || !c.chars().all(|ch| ch.is_ascii_uppercase()) {
        return Err(AppError::BadRequest(
            "a currency is three letters, such as USD".into(),
        ));
    }
    Ok(c)
}

async fn record_status(
    tx: &mut Tx,
    order: Uuid,
    status: OrderStatus,
    note: Option<String>,
    at: DateTime<Utc>,
) -> AppResult<()> {
    tx.run(
        q(
            "INSERT INTO order_events (id, order_id, status, note, created_at) \
           VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(new_id())
        .bind(order)
        .bind(status)
        .bind(note)
        .bind(at),
    )
    .await?;
    if status == OrderStatus::Shipped {
        tx.run(
            q("UPDATE orders SET shipped_at = coalesce(shipped_at, $2) WHERE id = $1")
                .bind(order)
                .bind(at),
        )
        .await?;
    }
    Ok(())
}

/// Writes the order's fields and items; `id` is new when `created`.
async fn write(tx: &mut Tx, me: Uuid, id: Uuid, input: &NewOrder, created: bool) -> AppResult<()> {
    if input.items.len() > MAX_ITEMS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_ITEMS} items"
        )));
    }
    let items: Vec<CleanItem> = input
        .items
        .iter()
        .map(clean_item)
        .collect::<AppResult<_>>()?;
    if created {
        // Order numbers are the account's highest plus one.
        lock_account(tx, me).await?;
    } else {
        lock_order(tx, me, id).await?;
    }
    if let Some(c) = input.customer_id {
        yours(tx, "customers", me, c, "customer").await?;
    }
    if let Some(a) = input.address_id {
        let Some(c) = input.customer_id else {
            return Err(AppError::BadRequest(
                "an address needs the order's customer".into(),
            ));
        };
        let found: Option<Uuid> = tx
            .scalar_opt(
                q("SELECT id FROM customer_addresses WHERE id = $1 AND customer_id = $2")
                    .bind(a)
                    .bind(c),
            )
            .await?;
        if found.is_none() {
            return Err(AppError::BadRequest(
                "no such address for that customer".into(),
            ));
        }
    }
    for i in &items {
        if let Some(m) = i.model_id {
            yours(tx, "models", me, m, "model").await?;
        }
        if let Some(f) = i.filament_id {
            yours(tx, "filaments", me, f, "filament").await?;
        }
    }
    let currency = match input.currency.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(c) => currency(c)?,
        None => default_currency(tx, me).await?,
    };
    let at = now();
    let source = text(input.source.as_deref(), "where it came from", 200)?;
    let external_ref = text(input.external_ref.as_deref(), "its number there", 200)?;
    let carrier = text(input.carrier.as_deref(), "the carrier", 100)?;
    let tracking = text(input.tracking.as_deref(), "the tracking number", 200)?;
    let notes = text(input.notes.as_deref(), "notes", 5000)?;
    let invoice_note = text(input.invoice_note.as_deref(), "the invoice note", 2000)?;
    let discount = money(input.discount, "a discount")?;
    let subtotal: Decimal = items
        .iter()
        .map(|i| Decimal::from(i.quantity) * i.unit_price)
        .sum();
    if discount > subtotal {
        return Err(AppError::BadRequest(
            "The discount is more than the items come to.".into(),
        ));
    }
    let shipping = money(input.shipping, "shipping")?;
    let tax = money(input.tax, "tax")?;

    if created {
        let last: i32 = tx
            .scalar(q("SELECT coalesce(max(number), 0) FROM orders WHERE owner_id = $1").bind(me))
            .await?;
        let status = input.status.unwrap_or(OrderStatus::Quote);
        tx.run(
            q(r#"
            INSERT INTO orders (id, owner_id, number, customer_id, status, source, external_ref,
                                currency, discount, shipping, tax, due_date, carrier,
                                tracking, notes, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $16)
            "#)
            .bind(id)
            .bind(me)
            .bind(last + 1)
            .bind(input.customer_id)
            .bind(status)
            .bind(source)
            .bind(external_ref)
            .bind(currency)
            .bind(discount)
            .bind(shipping)
            .bind(tax)
            .bind(input.due_date)
            .bind(carrier)
            .bind(tracking)
            .bind(notes)
            .bind(at),
        )
        .await?;
        record_status(tx, id, status, None, at).await?;
    } else {
        let before: Option<OrderStatus> = tx
            .scalar_opt(
                q("SELECT status FROM orders WHERE id = $1 AND owner_id = $2")
                    .bind(id)
                    .bind(me),
            )
            .await?;
        let Some(before) = before else {
            return Err(AppError::NotFound("order"));
        };
        let status = input.status.unwrap_or(before);
        tx.run(
            q(r#"
            UPDATE orders SET customer_id = $3, status = $4, source = $5, external_ref = $6,
                              currency = $7, discount = $8, shipping = $9, tax = $10,
                              due_date = $11, updated_at = $12,
                              carrier = $13, tracking = $14, notes = $15
            WHERE id = $1 AND owner_id = $2
            "#)
            .bind(id)
            .bind(me)
            .bind(input.customer_id)
            .bind(status)
            .bind(source)
            .bind(external_ref)
            .bind(currency)
            .bind(discount)
            .bind(shipping)
            .bind(tax)
            .bind(input.due_date)
            .bind(at)
            .bind(carrier)
            .bind(tracking)
            .bind(notes),
        )
        .await?;
        if status != before {
            record_status(tx, id, status, None, at).await?;
        }
    }
    tx.run(
        q("UPDATE orders SET address_id = $2, invoice_note = $3 WHERE id = $1")
            .bind(id)
            .bind(input.address_id)
            .bind(invoice_note),
    )
    .await?;

    // The items: the ones sent with an id of this order's are changed, the
    // others are new, and the order's items not sent go.
    let existing: Vec<Uuid> = tx
        .all::<(Uuid,)>(q("SELECT id FROM order_items WHERE order_id = $1").bind(id))
        .await?
        .into_iter()
        .map(|(i,)| i)
        .collect();
    let kept: HashSet<Uuid> = items
        .iter()
        .filter_map(|i| i.id)
        .filter(|i| existing.contains(i))
        .collect();
    for gone in existing.iter().filter(|i| !kept.contains(i)) {
        tx.run(q("DELETE FROM order_item_prints WHERE item_id = $1").bind(*gone))
            .await?;
        tx.run(q("DELETE FROM order_items WHERE id = $1").bind(*gone))
            .await?;
    }
    for (n, i) in items.into_iter().enumerate() {
        let sort_order = n as i32;
        match i.id.filter(|i| kept.contains(i)) {
            Some(item) => {
                tx.run(
                    q(r#"
                    UPDATE order_items SET sort_order = $2, description = $3, model_id = $4,
                                           filament_id = $5, quantity = $6, unit_price = $7,
                                           notes = $8
                    WHERE id = $1
                    "#)
                    .bind(item)
                    .bind(sort_order)
                    .bind(i.description)
                    .bind(i.model_id)
                    .bind(i.filament_id)
                    .bind(i.quantity)
                    .bind(i.unit_price)
                    .bind(i.notes),
                )
                .await?;
            }
            None => {
                tx.run(
                    q(r#"
                    INSERT INTO order_items (id, order_id, sort_order, description, model_id,
                                             filament_id, quantity, unit_price, notes)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                    "#)
                    .bind(new_id())
                    .bind(id)
                    .bind(sort_order)
                    .bind(i.description)
                    .bind(i.model_id)
                    .bind(i.filament_id)
                    .bind(i.quantity)
                    .bind(i.unit_price)
                    .bind(i.notes),
                )
                .await?;
            }
        }
    }
    if input.paid {
        let (total, paid) = owed(tx, id).await?;
        if total > paid {
            // Dated by the caller's own calendar where it says, since late
            // in the evening in America the UTC date is already tomorrow.
            let on = input.paid_on.unwrap_or_else(|| at.date_naive());
            insert_payment(tx, id, total - paid, None, on, None).await?;
        }
    }
    settle(tx, id, at).await?;
    Ok(())
}

pub async fn create(pool: &Db, me: Uuid, input: &NewOrder) -> AppResult<Order> {
    let id = new_id();
    let mut tx = pool.begin().await?;
    write(&mut tx, me, id, input, true).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

pub async fn update(pool: &Db, me: Uuid, id: Uuid, input: &NewOrder) -> AppResult<Order> {
    let mut tx = pool.begin().await?;
    write(&mut tx, me, id, input, false).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

/// Moves the order on (or back), noting why.
pub async fn set_status(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    status: OrderStatus,
    note: Option<&str>,
) -> AppResult<Order> {
    let note = text(note, "a note", 2000)?;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let before: Option<OrderStatus> = tx
        .scalar_opt(
            q("SELECT status FROM orders WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    let Some(before) = before else {
        return Err(AppError::NotFound("order"));
    };
    if before != status || note.is_some() {
        let at = now();
        tx.run(
            q("UPDATE orders SET status = $2, updated_at = $3 WHERE id = $1")
                .bind(id)
                .bind(status)
                .bind(at),
        )
        .await?;
        record_status(&mut tx, id, status, note, at).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Its prints stay; they're just no longer for it.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    // Not left to ON DELETE CASCADE alone, which keeps every backend the same.
    tx.run(
        q("DELETE FROM order_item_prints WHERE item_id IN \
           (SELECT id FROM order_items WHERE order_id = $1)")
        .bind(id),
    )
    .await?;
    tx.run(q("DELETE FROM order_items WHERE order_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM order_events WHERE order_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM order_payments WHERE order_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM orders WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The order's item, checked to be yours.
async fn item_of(tx: &mut Tx, me: Uuid, order: Uuid, item: Uuid) -> AppResult<()> {
    let found: Option<Uuid> = tx
        .scalar_opt(
            q(
                "SELECT i.id FROM order_items i JOIN orders o ON o.id = i.order_id \
               WHERE i.id = $1 AND o.id = $2 AND o.owner_id = $3",
            )
            .bind(item)
            .bind(order)
            .bind(me),
        )
        .await?;
    if found.is_none() {
        return Err(AppError::NotFound("order item"));
    }
    Ok(())
}

/// Counts a print toward an item: it made `pieces` of it. Linking it again
/// changes the pieces.
pub async fn link_print(
    pool: &Db,
    me: Uuid,
    order: Uuid,
    item: Uuid,
    input: &LinkOrderPrint,
) -> AppResult<Order> {
    if !(1..=MAX_QUANTITY).contains(&input.pieces) {
        return Err(AppError::BadRequest(format!(
            "a print makes 1 to {MAX_QUANTITY} pieces"
        )));
    }
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let print: Option<Uuid> = tx
        .scalar_opt(
            q("SELECT id FROM prints WHERE id = $1 AND owner_id = $2")
                .bind(input.print_id)
                .bind(me),
        )
        .await?;
    if print.is_none() {
        return Err(AppError::BadRequest("no such print".into()));
    }
    tx.run(
        q("DELETE FROM order_item_prints WHERE item_id = $1 AND print_id = $2")
            .bind(item)
            .bind(input.print_id),
    )
    .await?;
    tx.run(
        q("INSERT INTO order_item_prints (item_id, print_id, pieces) VALUES ($1, $2, $3)")
            .bind(item)
            .bind(input.print_id)
            .bind(input.pieces),
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

/// Marks `pieces` of an item printed by hand, besides the prints counted
/// toward it.
pub async fn set_printed_by_hand(
    pool: &Db,
    me: Uuid,
    order: Uuid,
    item: Uuid,
    input: &MarkPrinted,
) -> AppResult<Order> {
    if !(0..=MAX_QUANTITY).contains(&input.pieces) {
        return Err(AppError::BadRequest(format!(
            "pieces printed by hand are 0 to {MAX_QUANTITY}"
        )));
    }
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    tx.run(
        q("UPDATE order_items SET printed_by_hand = $2 WHERE id = $1")
            .bind(item)
            .bind(input.pieces),
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

pub async fn unlink_print(
    pool: &Db,
    me: Uuid,
    order: Uuid,
    item: Uuid,
    print: Uuid,
) -> AppResult<Order> {
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let n = tx
        .run(
            q("DELETE FROM order_item_prints WHERE item_id = $1 AND print_id = $2")
                .bind(item)
                .bind(print),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("print"));
    }
    tx.commit().await?;
    get(pool, me, order).await
}

// -----------------------------------------------------------------------------
// Payments
// -----------------------------------------------------------------------------

/// The most payments one order holds.
const MAX_PAYMENTS: usize = 500;

#[derive(sqlx::FromRow)]
struct Sum {
    #[sqlx(try_from = "OptDec")]
    v: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct Charges {
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
}

/// The order's total and what has been paid toward it.
async fn owed(tx: &mut Tx, id: Uuid) -> AppResult<(Decimal, Decimal)> {
    let items: Sum = tx
        .one(
            q("SELECT sum(quantity * unit_price) AS v FROM order_items WHERE order_id = $1")
                .bind(id),
        )
        .await?;
    let c: Charges = tx
        .one(q("SELECT discount, shipping, tax FROM orders WHERE id = $1").bind(id))
        .await?;
    let paid: Sum = tx
        .one(q("SELECT sum(amount) AS v FROM order_payments WHERE order_id = $1").bind(id))
        .await?;
    let total = (items.v.unwrap_or_default() - c.discount + c.shipping + c.tax).round_dp(2);
    Ok((total, paid.v.unwrap_or_default().round_dp(2)))
}

/// Notes when the payments first covered the total, or clears it while
/// something is owed.
async fn settle(tx: &mut Tx, id: Uuid, at: DateTime<Utc>) -> AppResult<()> {
    let (total, paid) = owed(tx, id).await?;
    let covered = paid > Decimal::ZERO && paid >= total;
    tx.run(
        q(
            "UPDATE orders SET paid_at = CASE WHEN $2 THEN coalesce(paid_at, $3) ELSE NULL END \
           WHERE id = $1",
        )
        .bind(id)
        .bind(covered)
        .bind(at),
    )
    .await?;
    Ok(())
}

async fn insert_payment(
    tx: &mut Tx,
    order: Uuid,
    amount: Decimal,
    method: Option<String>,
    paid_on: NaiveDate,
    note: Option<String>,
) -> AppResult<()> {
    tx.run(
        q(
            "INSERT INTO order_payments (id, order_id, amount, method, paid_on, note, created_at) \
           VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(new_id())
        .bind(order)
        .bind(amount)
        .bind(method)
        .bind(paid_on)
        .bind(note)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// Locks the order's row until the transaction ends, by writing it, and
/// fails unless the order is yours. Every change to an order, its items or
/// its payments takes this lock as its first statement, so two changes at
/// once queue one behind the other: neither reads a balance the other is
/// about to change (PostgreSQL, MySQL), and on SQLite the transaction is a
/// writer from the start, so it waits its turn rather than failing with
/// "database is locked" when it tries to become one.
async fn lock_order(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = tx
        .run(
            q("UPDATE orders SET updated_at = $3 WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me)
                .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("order"));
    }
    Ok(())
}

/// Locks the account's row until the transaction ends, by writing it: for
/// numbering a new order (the highest number plus one) and counting payment
/// methods, where two requests at once would otherwise read the same count.
async fn lock_account(tx: &mut Tx, me: Uuid) -> AppResult<()> {
    tx.run(q("UPDATE users SET updated_at = updated_at WHERE id = $1").bind(me))
        .await?;
    Ok(())
}

/// Records money paid toward the order.
pub async fn add_payment(pool: &Db, me: Uuid, id: Uuid, input: &NewPayment) -> AppResult<Order> {
    let amount = money(input.amount, "a payment")?;
    if amount <= Decimal::ZERO {
        return Err(AppError::BadRequest("a payment is more than 0".into()));
    }
    let method = text(input.method.as_deref(), "the payment method", 100)?;
    let note = text(input.note.as_deref(), "a note", 500)?;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM order_payments WHERE order_id = $1").bind(id))
        .await?;
    if count as usize >= MAX_PAYMENTS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_PAYMENTS} payments"
        )));
    }
    let at = now();
    let paid_on = input.paid_on.unwrap_or_else(|| at.date_naive());
    insert_payment(&mut tx, id, amount, method, paid_on, note).await?;
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

pub async fn delete_payment(pool: &Db, me: Uuid, id: Uuid, payment: Uuid) -> AppResult<Order> {
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let gone = tx
        .run(
            q("DELETE FROM order_payments WHERE id = $1 AND order_id = $2")
                .bind(payment)
                .bind(id),
        )
        .await?;
    if gone == 0 {
        return Err(AppError::NotFound("payment"));
    }
    let at = now();
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

// -----------------------------------------------------------------------------
// Payment methods
// -----------------------------------------------------------------------------

/// The most payment methods an account keeps.
const MAX_METHODS: i64 = 50;

const METHOD_COLUMNS: &str =
    "id, name, details, surcharge_pct, surcharge_flat, recommended, on_invoices";

pub async fn payment_methods(pool: &Db, me: Uuid) -> AppResult<Vec<PaymentMethod>> {
    Ok(pool
        .all(
            q(format!(
                "SELECT {METHOD_COLUMNS} FROM payment_methods WHERE owner_id = $1 \
                 ORDER BY sort_order, created_at, id"
            ))
            .bind(me),
        )
        .await?)
}

struct CleanMethod {
    name: String,
    details: Option<String>,
    surcharge_pct: Decimal,
    surcharge_flat: Decimal,
}

fn clean_method(input: &NewPaymentMethod) -> AppResult<CleanMethod> {
    let name = text(Some(&input.name), "a payment method's name", 100)?
        .ok_or_else(|| AppError::BadRequest("a payment method needs a name".into()))?;
    let pct = input.surcharge_pct.round_dp(2);
    if pct < Decimal::ZERO || pct > Decimal::ONE_HUNDRED {
        return Err(AppError::BadRequest("a surcharge is 0 to 100%".into()));
    }
    Ok(CleanMethod {
        name,
        details: text(input.details.as_deref(), "a payment method's details", 500)?,
        surcharge_pct: pct,
        surcharge_flat: money(input.surcharge_flat, "a surcharge")?,
    })
}

async fn method(pool: &Db, me: Uuid, id: Uuid) -> AppResult<PaymentMethod> {
    pool.opt(
        q(format!(
            "SELECT {METHOD_COLUMNS} FROM payment_methods WHERE owner_id = $1 AND id = $2"
        ))
        .bind(me)
        .bind(id),
    )
    .await?
    .ok_or(AppError::NotFound("payment method"))
}

pub async fn add_payment_method(
    pool: &Db,
    me: Uuid,
    input: &NewPaymentMethod,
) -> AppResult<PaymentMethod> {
    let m = clean_method(input)?;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM payment_methods WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_METHODS {
        return Err(AppError::BadRequest(format!(
            "you can keep at most {MAX_METHODS} payment methods"
        )));
    }
    let last: i32 = tx
        .scalar(
            q("SELECT coalesce(max(sort_order), -1) FROM payment_methods WHERE owner_id = $1")
                .bind(me),
        )
        .await?;
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO payment_methods (id, owner_id, name, details, surcharge_pct, surcharge_flat,
                                     recommended, on_invoices, sort_order, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#)
        .bind(id)
        .bind(me)
        .bind(m.name)
        .bind(m.details)
        .bind(m.surcharge_pct)
        .bind(m.surcharge_flat)
        .bind(input.recommended)
        .bind(input.on_invoices)
        .bind(last + 1)
        .bind(now()),
    )
    .await?;
    tx.commit().await?;
    method(pool, me, id).await
}

pub async fn update_payment_method(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &NewPaymentMethod,
) -> AppResult<PaymentMethod> {
    let m = clean_method(input)?;
    let changed = pool
        .run(
            q(r#"
            UPDATE payment_methods SET name = $3, details = $4, surcharge_pct = $5,
                                       surcharge_flat = $6, recommended = $7, on_invoices = $8
            WHERE id = $1 AND owner_id = $2
            "#)
            .bind(id)
            .bind(me)
            .bind(m.name)
            .bind(m.details)
            .bind(m.surcharge_pct)
            .bind(m.surcharge_flat)
            .bind(input.recommended)
            .bind(input.on_invoices),
        )
        .await?;
    if changed == 0 {
        return Err(AppError::NotFound("payment method"));
    }
    method(pool, me, id).await
}

/// Payments made this way keep its name.
pub async fn delete_payment_method(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let gone = pool
        .run(
            q("DELETE FROM payment_methods WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if gone == 0 {
        return Err(AppError::NotFound("payment method"));
    }
    Ok(())
}
