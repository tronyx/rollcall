//! Who an order is for, kept on the order once it's past Quote: the
//! customer's name, email, phone and the address it ships to, as they were.
//! Editing or deleting the customer then leaves the order and its invoice
//! as they were, until you ask for the customer's current details.

use super::{
    history::{self, By},
    *,
};
use serde_json::{Value, json};

/// The customer and address the order has now, as they are.
async fn current(tx: &mut Tx, id: Uuid) -> AppResult<CustomerDetails> {
    #[derive(sqlx::FromRow)]
    struct Who {
        name: Option<String>,
        email: Option<String>,
        phone: Option<String>,
        kind: Option<CustomerKind>,
        company: Option<String>,
        tax_id: Option<String>,
    }
    let who: Option<Who> = tx
        .opt(
            q(
                "SELECT c.name, c.email, c.phone, c.kind, c.company, c.tax_id FROM orders o \
               JOIN customers c ON c.id = o.customer_id WHERE o.id = $1",
            )
            .bind(id),
        )
        .await?;
    let ships = lines(tx, id, "address_id").await?;
    let bills = lines(tx, id, "billing_address_id").await?;
    let who = who.unwrap_or(Who {
        name: None,
        email: None,
        phone: None,
        kind: None,
        company: None,
        tax_id: None,
    });
    Ok(CustomerDetails {
        company: who
            .company
            .filter(|_| who.kind == Some(CustomerKind::Business)),
        name: who.name,
        email: who.email,
        phone: who.phone,
        address: ships,
        billing: bills,
        tax_id: who.tax_id,
        copied_at: None,
    })
}

/// The lines of the address in the order's `column`, as they are now.
async fn lines(tx: &mut Tx, id: Uuid, column: &str) -> AppResult<Option<ShipTo>> {
    #[derive(sqlx::FromRow)]
    struct Lines {
        label: String,
        recipient: Option<String>,
        line1: String,
        line2: Option<String>,
        city: Option<String>,
        region: Option<String>,
        postal_code: Option<String>,
        country: Option<String>,
        country_code: Option<String>,
    }
    let at: Option<Lines> = tx
        .opt(
            q(format!(
                "SELECT a.label, a.recipient, a.line1, a.line2, a.city, a.region, a.postal_code, \
                 a.country, a.country_code FROM orders o \
                 JOIN customer_addresses a ON a.id = o.{column} WHERE o.id = $1"
            ))
            .bind(id),
        )
        .await?;
    Ok(at.map(|a| ShipTo {
        label: a.label,
        recipient: a.recipient,
        line1: a.line1,
        line2: a.line2,
        city: a.city,
        region: a.region,
        postal_code: a.postal_code,
        country: a.country,
        country_code: a.country_code,
    }))
}

/// Copies the customer's current details onto the order.
async fn copy(tx: &mut Tx, id: Uuid) -> AppResult<CustomerDetails> {
    let mut d = current(tx, id).await?;
    d.copied_at = Some(now());
    tx.run(
        q("UPDATE orders SET customer_details = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_string(&d).map_err(|e| AppError::Internal(e.into()))?),
    )
    .await?;
    Ok(d)
}

/// After a change to the order: a quote follows its customer, so it keeps
/// no copy. Past Quote it keeps the copy it has, and takes one when it
/// leaves Quote, has none, or gets another customer or address. `before`
/// is the order's history snapshot from before the change ({} for a new
/// order).
pub(super) async fn keep(tx: &mut Tx, id: Uuid, before: &Value) -> AppResult<()> {
    #[derive(sqlx::FromRow)]
    struct Now {
        status: OrderStatus,
        customer_id: Option<Uuid>,
        address_id: Option<Uuid>,
        billing_address_id: Option<Uuid>,
        customer_details: Option<String>,
    }
    let o: Now = tx
        .one(
            q(
                "SELECT status, customer_id, address_id, billing_address_id, customer_details \
               FROM orders WHERE id = $1",
            )
            .bind(id),
        )
        .await?;
    if o.status == OrderStatus::Quote {
        if o.customer_details.is_some() {
            tx.run(q("UPDATE orders SET customer_details = NULL WHERE id = $1").bind(id))
                .await?;
        }
        return Ok(());
    }
    let was_quote = before
        .get("status")
        .is_none_or(|s| s == &json!(OrderStatus::Quote));
    let moved = before.get("customer_id") != Some(&json!(o.customer_id))
        || before.get("address_id") != Some(&json!(o.address_id))
        || before.get("billing_address_id") != Some(&json!(o.billing_address_id));
    if o.customer_details.is_none() || was_quote || moved {
        copy(tx, id).await?;
    }
    Ok(())
}

/// The details as a flat map, for the history to compare.
fn fields(d: &CustomerDetails) -> Value {
    let mut v = json!({
        "name": d.name, "company": d.company, "email": d.email, "phone": d.phone,
        "tax_id": d.tax_id
    });
    let a = d.address.as_ref();
    for (k, x) in [
        ("recipient", a.and_then(|a| a.recipient.clone())),
        ("line1", a.map(|a| a.line1.clone())),
        ("line2", a.and_then(|a| a.line2.clone())),
        ("city", a.and_then(|a| a.city.clone())),
        ("region", a.and_then(|a| a.region.clone())),
        ("postal_code", a.and_then(|a| a.postal_code.clone())),
        ("country", a.and_then(|a| a.country.clone())),
    ] {
        v[k] = json!(x);
    }
    // Where it bills, as one line: a change to it shows as one.
    v["billing"] = json!(d.billing.as_ref().map(|b| {
        [
            b.recipient.clone(),
            Some(b.line1.clone()),
            b.line2.clone(),
            b.city.clone(),
            b.region.clone(),
            b.postal_code.clone(),
            b.country.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ")
    }));
    v
}

/// Puts the customer's current details on an order past Quote, in place of
/// the ones it kept. A quote already shows them, so it's left as it is.
pub async fn refresh_details(pool: &Db, by: By, id: Uuid) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let (status, kept): (OrderStatus, Option<String>) = tx
        .one(q("SELECT status, customer_details FROM orders WHERE id = $1").bind(id))
        .await?;
    if status != OrderStatus::Quote {
        let was = kept
            .as_deref()
            .and_then(|k| serde_json::from_str::<CustomerDetails>(k).ok())
            .unwrap_or_default();
        let now = copy(&mut tx, id).await?;
        let changes = history::diff(&fields(&was), &fields(&now));
        if !changes.is_empty() {
            history::record(
                &mut tx,
                by,
                "order",
                id,
                Some(id),
                "details_refreshed",
                changes,
            )
            .await?;
        }
    }
    tx.commit().await?;
    get(pool, me, id).await
}
