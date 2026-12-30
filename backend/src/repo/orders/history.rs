//! The Shop's history: every change to an order and its payments, who made
//! it, when, and each field before and after. It's written in the change's
//! own transaction, so a change is never kept without it.

use super::*;
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Map, Value, json};

/// Who makes a change: the shop it's in, and the account that made it, or
/// none with `via` saying what did (Etsy).
#[derive(Debug, Clone, Copy)]
pub struct By {
    pub shop: Uuid,
    pub actor: Option<Uuid>,
    pub via: Option<&'static str>,
}

impl By {
    /// A change you make in your own shop.
    pub fn user(id: Uuid) -> Self {
        Self {
            shop: id,
            actor: Some(id),
            via: None,
        }
    }

    /// A change a member makes in the shop they work in.
    pub fn member(shop: Uuid, actor: Uuid) -> Self {
        Self {
            shop,
            actor: Some(actor),
            via: None,
        }
    }

    /// A change Etsy brought into the shop.
    pub fn etsy(shop: Uuid) -> Self {
        Self {
            shop,
            actor: None,
            via: Some(crate::etsy::SOURCE),
        }
    }

    /// A change WooCommerce brought into the shop.
    pub fn woo(shop: Uuid) -> Self {
        Self {
            shop,
            actor: None,
            via: Some(crate::woo::SOURCE),
        }
    }

    /// What a customer did with the link to their quote.
    pub fn customer(shop: Uuid) -> Self {
        Self {
            shop,
            actor: None,
            via: Some("The customer"),
        }
    }

    /// A payment Stripe took for the shop.
    pub fn stripe(shop: Uuid) -> Self {
        Self {
            shop,
            actor: None,
            via: Some(crate::stripe::SOURCE),
        }
    }
}

/// Keeps one change. `changes` holds each field's `[before, after]`.
pub(super) async fn record(
    tx: &mut Tx,
    by: By,
    entity: &str,
    entity_id: Uuid,
    order_id: Option<Uuid>,
    action: &str,
    changes: Map<String, Value>,
) -> AppResult<()> {
    tx.run(
        q(
            "INSERT INTO shop_history (id, owner_id, actor_id, via, at, entity, entity_id, \
           order_id, action, changes) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(new_id())
        .bind(by.shop)
        .bind(by.actor)
        .bind(by.via)
        .bind(now())
        .bind(entity)
        .bind(entity_id)
        .bind(order_id)
        .bind(action)
        .bind(Value::Object(changes).to_string()),
    )
    .await?;
    Ok(())
}

/// Each field that differs, as `[before, after]`. Fields missing on one
/// side count as null, so `diff(&json!({}), &x)` lists what `x` has.
pub(super) fn diff(before: &Value, after: &Value) -> Map<String, Value> {
    let empty = Map::new();
    let b = before.as_object().unwrap_or(&empty);
    let a = after.as_object().unwrap_or(&empty);
    let mut out = Map::new();
    for key in b.keys().chain(a.keys()) {
        if out.contains_key(key) {
            continue;
        }
        let (x, y) = (
            b.get(key).unwrap_or(&Value::Null),
            a.get(key).unwrap_or(&Value::Null),
        );
        if x != y {
            out.insert(key.clone(), json!([x, y]));
        }
    }
    out
}

/// A field `[before, after]`, for changes put together by hand.
pub(super) fn change(field: &str, before: Value, after: Value) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(field.into(), json!([before, after]));
    m
}

pub(super) fn num(d: Decimal) -> Value {
    json!(d.to_f64())
}

/// The order as its history compares it: what you set on it, not what's
/// worked out from it.
pub(super) async fn snapshot(tx: &mut Tx, id: Uuid) -> AppResult<Value> {
    #[derive(sqlx::FromRow)]
    struct Row {
        customer_id: Option<Uuid>,
        address_id: Option<Uuid>,
        billing_address_id: Option<Uuid>,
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
        #[sqlx(try_from = "OptDec")]
        tax_included: Option<Decimal>,
        tax_mode: Option<crate::models::TaxMode>,
        ordered_on: Option<NaiveDate>,
        due_date: Option<NaiveDate>,
        payment_due_on: Option<NaiveDate>,
        valid_until: Option<NaiveDate>,
        #[sqlx(try_from = "OptDec")]
        deposit_pct: Option<Decimal>,
        #[sqlx(try_from = "OptDec")]
        deposit_fixed: Option<Decimal>,
        delivery_method: DeliveryMethod,
        carrier: Option<String>,
        tracking: Option<String>,
        notes: Option<String>,
        invoice_note: Option<String>,
    }
    #[derive(sqlx::FromRow)]
    struct Item {
        description: String,
        sku: Option<String>,
        quantity: i32,
        #[sqlx(try_from = "Dec")]
        unit_price: Decimal,
        plates: i32,
        model_id: Option<Uuid>,
        filament_id: Option<Uuid>,
        notes: Option<String>,
        taxable: Option<bool>,
    }
    let Some(o): Option<Row> = tx
        .opt(
            q(
                "SELECT customer_id, address_id, billing_address_id, status, source, external_ref, currency, discount, \
               shipping, tax, tax_included, tax_mode, ordered_on, due_date, payment_due_on, valid_until, deposit_pct, deposit_fixed, delivery_method, carrier, tracking, notes, \
               invoice_note FROM orders WHERE id = $1",
            )
            .bind(id),
        )
        .await?
    else {
        return Ok(json!({}));
    };
    let items: Vec<Item> = tx
        .all(
            q(
                "SELECT description, sku, quantity, unit_price, plates, model_id, filament_id, notes, \
               taxable FROM order_items WHERE order_id = $1 ORDER BY sort_order, id",
            )
            .bind(id),
        )
        .await?;
    Ok(json!({
        "customer_id": o.customer_id,
        "address_id": o.address_id,
        "billing_address_id": o.billing_address_id,
        "status": o.status,
        "source": o.source,
        "external_ref": o.external_ref,
        "currency": o.currency.trim(),
        "discount": num(o.discount),
        "shipping": num(o.shipping),
        "tax": num(o.tax),
        "tax_included": num(o.tax_included.unwrap_or_default()),
        "tax_mode": o.tax_mode.unwrap_or_default(),
        "tax_rate": tax_rate(tx, id).await?,
        "ordered_on": o.ordered_on,
        "due_date": o.due_date,
        "payment_due_on": o.payment_due_on,
        "valid_until": o.valid_until,
        // "50%", or an amount.
        "deposit": o
            .deposit_pct
            .map(|p| json!(format!("{}%", p.normalize())))
            .or(o.deposit_fixed.map(num)),
        "delivery_method": o.delivery_method,
        "carrier": o.carrier,
        "tracking": o.tracking,
        "notes": o.notes,
        "invoice_note": o.invoice_note,
        "items": items.iter().map(|i| json!({
            "description": i.description,
            "sku": i.sku,
            "quantity": i.quantity,
            "unit_price": num(i.unit_price),
            "plates": i.plates,
            "model_id": i.model_id,
            "filament_id": i.filament_id,
            "notes": i.notes,
            "taxable": i.taxable.unwrap_or(true),
        })).collect::<Vec<_>>(),
    }))
}

/// The rate an order's tax is worked out from, as its history names it:
/// "Austin, TX 8.25%", or why it has none.
async fn tax_rate(tx: &mut Tx, id: Uuid) -> AppResult<Value> {
    #[derive(sqlx::FromRow)]
    struct Row {
        name: String,
        untaxed_reason: Option<String>,
    }
    #[derive(sqlx::FromRow)]
    struct Part {
        #[sqlx(try_from = "Dec")]
        rate: Decimal,
    }
    let Some(r): Option<Row> = tx
        .opt(q("SELECT name, untaxed_reason FROM order_tax WHERE order_id = $1").bind(id))
        .await?
    else {
        return Ok(Value::Null);
    };
    if let Some(why) = r.untaxed_reason {
        return Ok(json!(format!("No tax ({why})")));
    }
    let parts: Vec<Part> = tx
        .all(q("SELECT rate FROM order_taxes WHERE order_id = $1").bind(id))
        .await?;
    let total: Decimal = parts.iter().map(|p| p.rate).sum();
    Ok(json!(format!("{} {}%", r.name, total.normalize())))
}

/// A payment as its history keeps it.
pub(super) fn payment_fields(
    kind: PaymentKind,
    amount: Decimal,
    method: Option<&str>,
    paid_on: NaiveDate,
    note: Option<&str>,
) -> Value {
    json!({ "kind": kind, "amount": num(amount), "method": method, "paid_on": paid_on, "note": note })
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    at: DateTime<Utc>,
    actor_id: Option<Uuid>,
    actor_name: Option<String>,
    via: Option<String>,
    entity: String,
    entity_id: Uuid,
    order_id: Option<Uuid>,
    action: String,
    changes: String,
}

const ENTRY_COLUMNS: &str = "h.at, h.actor_id, u.username AS actor_name, h.via, h.entity, \
     h.entity_id, h.order_id, h.action, h.changes \
     FROM shop_history h LEFT JOIN users u ON u.id = h.actor_id";

fn entry(r: EntryRow) -> HistoryEntry {
    HistoryEntry {
        at: r.at,
        actor_id: r.actor_id,
        actor_name: r.actor_name,
        via: r.via,
        entity: r.entity,
        entity_id: r.entity_id,
        order_id: r.order_id,
        action: r.action,
        changes: serde_json::from_str(&r.changes).unwrap_or(Value::Null),
    }
}

/// A customer's history, newest first: what happened to their orders, and
/// to them (such as a merge), the latest 200.
pub async fn customer_history(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<HistoryEntry>> {
    customer_entries(pool, me, id, Some(200)).await
}

/// A customer's history, newest first: the latest `limit`, or all of it.
pub(super) async fn customer_entries(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    limit: Option<u32>,
) -> AppResult<Vec<HistoryEntry>> {
    let found: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM customers WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if found.is_none() {
        return Err(AppError::NotFound("customer"));
    }
    let rows: Vec<EntryRow> = pool
        .all(
            q(format!(
                "SELECT {ENTRY_COLUMNS} WHERE h.owner_id = $1 \
                 AND ((h.entity = 'customer' AND h.entity_id = $2) \
                      OR h.order_id IN (SELECT o.id FROM orders o \
                                        WHERE o.owner_id = $1 AND o.customer_id = $2)) \
                 ORDER BY h.at DESC, h.id DESC{}",
                limit.map(|n| format!(" LIMIT {n}")).unwrap_or_default()
            ))
            .bind(me)
            .bind(id),
        )
        .await?;
    Ok(rows.into_iter().map(entry).collect())
}

/// The order's history, newest first. It's there after the order is
/// deleted, too.
pub async fn order_history(pool: &Db, me: Uuid, order: Uuid) -> AppResult<Vec<HistoryEntry>> {
    let rows: Vec<EntryRow> = pool
        .all(
            q(format!(
                "SELECT {ENTRY_COLUMNS} WHERE h.owner_id = $1 AND h.order_id = $2 \
                 ORDER BY h.at DESC, h.id DESC"
            ))
            .bind(me)
            .bind(order),
        )
        .await?;
    if rows.is_empty() {
        // Not yours, or not an order: the same as anything else not found.
        let found: Option<Uuid> = pool
            .scalar_opt(
                q("SELECT id FROM orders WHERE id = $1 AND owner_id = $2")
                    .bind(order)
                    .bind(me),
            )
            .await?;
        if found.is_none() {
            return Err(AppError::NotFound("order"));
        }
    }
    Ok(rows.into_iter().map(entry).collect())
}
