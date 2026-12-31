//! Duplicating an order: a new Quote to check before it counts, with the
//! same customer, addresses, items and tax choice. The money, prints,
//! credit notes, dates, shipment and numbers stay with the original.

use super::{
    history::{self, By},
    write, *,
};
use crate::models::{NewOrder, NewOrderLine, OrderStatus, TaxChoice, TaxMode};
use serde_json::{Value, json};

/// Whether an address is still one the customer has.
async fn kept_address(tx: &mut Tx, id: Option<Uuid>) -> AppResult<Option<Uuid>> {
    let Some(id) = id else { return Ok(None) };
    Ok(tx
        .scalar_opt::<Uuid>(
            q("SELECT id FROM customer_addresses WHERE id = $1 AND archived_at IS NULL").bind(id),
        )
        .await?)
}

/// Whether a saved rate is still offered to new orders.
async fn kept_rate(tx: &mut Tx, me: Uuid, id: Option<Uuid>) -> AppResult<Option<Uuid>> {
    let Some(id) = id else { return Ok(None) };
    Ok(tx
        .scalar_opt::<Uuid>(
            q("SELECT id FROM tax_rates WHERE id = $1 AND owner_id = $2 AND archived_at IS NULL")
                .bind(id)
                .bind(me),
        )
        .await?)
}

pub async fn duplicate(pool: &Db, by: By, id: Uuid) -> AppResult<Order> {
    let from = get(pool, by.shop, id).await?;
    let mut tx = pool.begin().await?;
    let tax_details = match from.tax_mode {
        TaxMode::Manual => None,
        TaxMode::Untaxed => from.tax_details.as_ref().map(|t| TaxChoice {
            mode: TaxMode::Untaxed,
            untaxed_reason: t.untaxed_reason,
            untaxed_note: t.untaxed_note.clone(),
            ..TaxChoice::default()
        }),
        TaxMode::Rate => match from.tax_details.as_ref() {
            None => None,
            Some(t) => {
                // The saved rate as it is now, while it's offered; else the
                // order's own copy, typed.
                let saved = kept_rate(&mut tx, by.shop, t.rate_id).await?;
                Some(TaxChoice {
                    mode: TaxMode::Rate,
                    rate_id: saved,
                    parts: saved.is_none().then(|| {
                        t.parts
                            .iter()
                            .map(|p| crate::models::TaxRatePart {
                                name: p.name.clone(),
                                rate: p.rate,
                            })
                            .collect()
                    }),
                    name: Some(t.name.clone()),
                    label: Some(t.label.clone()),
                    prices_include: Some(t.prices_include),
                    shipping_taxed: Some(t.shipping_taxed),
                    round_each: Some(t.round_each),
                    ..TaxChoice::default()
                })
            }
        },
    };
    let address_id = kept_address(&mut tx, from.address_id).await?;
    let billing_address_id = kept_address(&mut tx, from.billing_address_id).await?;
    let input = NewOrder {
        customer_id: from.customer_id,
        address_id,
        billing_address_id,
        status: Some(OrderStatus::Quote),
        source: from.source.clone(),
        external_ref: None,
        currency: Some(from.currency.clone()),
        discount: from.discount,
        shipping: from.shipping,
        tax: (from.tax_mode == TaxMode::Manual).then_some(from.tax),
        tax_details,
        ordered_on: None,
        due_date: None,
        payment_due_on: None,
        valid_until: None,
        deposit: from.deposit.as_ref().map(|d| {
            Some(crate::models::NewDeposit {
                pct: d.pct,
                fixed: d.fixed,
            })
        }),
        delivery_method: Some(from.delivery_method),
        paid: false,
        paid_on: None,
        carrier: from.carrier.clone(),
        tracking: None,
        notes: from.notes.clone(),
        invoice_note: from.invoice_note.clone(),
        items: from
            .items
            .iter()
            .map(|i| NewOrderLine {
                id: None,
                description: i.description.clone(),
                model_id: i.model_id,
                filament_id: i.filament_id,
                quantity: i.quantity,
                plates: Some(i.plates),
                unit_price: i.unit_price,
                notes: i.notes.clone(),
                taxable: Some(i.taxable),
                sku: i.sku.clone(),
                source_item: None,
                product_option_id: Some(i.product_option_id),
                remember_product: None,
            })
            .collect(),
        version: None,
    };
    let new = new_id();
    write::write(&mut tx, by, new, &input, true).await?;
    history::record(
        &mut tx,
        by,
        "order",
        new,
        Some(new),
        "duplicated",
        history::change("from", Value::Null, json!(from.number)),
    )
    .await?;
    tx.commit().await?;
    get(pool, by.shop, new).await
}
