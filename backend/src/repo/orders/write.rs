//! Changing orders: create, edit, status, delete, and linking prints to
//! items.

use super::{
    credits, details,
    history::{self, By},
    invoice_numbers,
    order_tax::{self, TaxLine},
    *,
};
use crate::models::NewDeposit;
use crate::models::{ItemTotals, OrderTotals};
use serde_json::json;

struct CleanItem {
    id: Option<Uuid>,
    description: String,
    model_id: Option<Uuid>,
    filament_id: Option<Uuid>,
    quantity: i32,
    plates: Option<i32>,
    unit_price: Decimal,
    notes: Option<String>,
    taxable: Option<bool>,
    /// Empty takes it away; none leaves it as it is.
    sku: Option<String>,
    source_item: Option<String>,
    /// None leaves it as it is.
    product_option_id: Option<Option<Uuid>>,
    remember_product: Option<bool>,
}

/// The most plates a piece of an item is printed on.
pub(super) const MAX_PLATES: i32 = 100;

fn clean_item(i: &NewOrderLine) -> AppResult<CleanItem> {
    let description = text(Some(&i.description), "an item's description", 500)?
        .ok_or_else(|| AppError::BadRequest("each item needs a description".into()))?;
    if !(1..=MAX_QUANTITY).contains(&i.quantity) {
        return Err(AppError::BadRequest(format!(
            "an item's quantity is 1 to {MAX_QUANTITY}"
        )));
    }
    if i.plates.is_some_and(|p| !(1..=MAX_PLATES).contains(&p)) {
        return Err(AppError::BadRequest(format!(
            "an item is printed on 1 to {MAX_PLATES} plates"
        )));
    }
    Ok(CleanItem {
        id: i.id,
        description,
        model_id: i.model_id,
        filament_id: i.filament_id,
        quantity: i.quantity,
        plates: i.plates,
        unit_price: money(i.unit_price, "an item's price")?,
        notes: text(i.notes.as_deref(), "an item's notes", 2000)?,
        taxable: i.taxable,
        sku: match &i.sku {
            None => None,
            Some(s) => Some(text(Some(s), "an item's SKU", 100)?.unwrap_or_default()),
        },
        source_item: i.source_item.clone(),
        product_option_id: i.product_option_id,
        remember_product: i.remember_product,
    })
}

/// What [`write`] would refuse in a new order whose tax is typed, found
/// without touching the database.
pub(super) fn check_new(o: &NewOrder) -> AppResult<()> {
    if o.items.is_empty() {
        return Err(AppError::BadRequest("it has no items".into()));
    }
    if o.items.len() > MAX_ITEMS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_ITEMS} items"
        )));
    }
    let items: Vec<CleanItem> = o.items.iter().map(clean_item).collect::<AppResult<_>>()?;
    let subtotal: Decimal = items
        .iter()
        .map(|i| Decimal::from(i.quantity) * i.unit_price)
        .sum();
    let shipping = money(o.shipping, "shipping")?;
    let tax = money(o.tax.unwrap_or_default(), "tax")?;
    if money(o.discount, "a discount")? > subtotal + shipping + tax {
        return Err(AppError::BadRequest(
            "the discount is more than the order comes to".into(),
        ));
    }
    if let Some(c) = o.currency.as_deref().filter(|c| !c.trim().is_empty()) {
        currency(c)?;
    }
    text(o.external_ref.as_deref(), "its number", 200)?;
    text(o.carrier.as_deref(), "the carrier", 100)?;
    text(o.tracking.as_deref(), "the tracking number", 200)?;
    text(o.notes.as_deref(), "notes", 5000)?;
    Ok(())
}

/// Fails unless `id` is a row of yours in `table`.
pub(super) async fn yours(
    tx: &mut Tx,
    table: &str,
    me: Uuid,
    id: Uuid,
    what: &'static str,
) -> AppResult<()> {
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

pub(super) async fn default_currency(tx: &mut Tx, me: Uuid) -> AppResult<String> {
    let c: Option<String> = tx
        .scalar_opt(q("SELECT default_currency FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(c.map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "USD".into()))
}

pub(super) fn currency(c: &str) -> AppResult<String> {
    let c = c.trim().to_uppercase();
    if c.len() != 3 || !c.chars().all(|ch| ch.is_ascii_uppercase()) {
        return Err(AppError::BadRequest(
            "a currency is three letters, such as USD".into(),
        ));
    }
    Ok(c)
}

pub(super) async fn record_status(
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
pub(super) async fn write(
    tx: &mut Tx,
    by: By,
    id: Uuid,
    input: &NewOrder,
    created: bool,
) -> AppResult<()> {
    let me = by.shop;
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
        // Made from the order as it was before this change, or refused:
        // the lock just moved the version on by one.
        if let Some(v) = input.version {
            let now: i32 = tx
                .scalar(q("SELECT version FROM orders WHERE id = $1").bind(id))
                .await?;
            if now != v + 1 {
                return Err(AppError::Conflict(
                    "This order changed after you opened it. Reload it to see the changes, \
                     then make yours again."
                        .into(),
                ));
            }
        }
    }
    let before = if created {
        json!({})
    } else {
        history::snapshot(tx, id).await?
    };
    let sold = if created {
        None
    } else {
        Some(costs::sold(tx, id).await?)
    };
    let held = if created {
        None
    } else {
        credits::held(tx, id).await?
    };
    if let Some(c) = input.customer_id {
        yours(tx, "customers", me, c, "customer").await?;
    }
    // Both addresses are the order's customer's.
    for a in [input.address_id, input.billing_address_id]
        .into_iter()
        .flatten()
    {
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
        if let Some(Some(o)) = i.product_option_id {
            yours(tx, "product_options", me, o, "product option").await?;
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
    let shipping = money(input.shipping, "shipping")?;
    let existing = (!created).then_some(id);
    let taxable = taxable_items(tx, existing, &items).await?;
    let (_, place) = order_tax::place_of(tx, existing, input).await?;
    let worked = order_tax::work_out(
        tx,
        me,
        existing,
        input,
        &tax_lines(&items, &taxable),
        discount,
        shipping,
        &currency,
        place.as_ref(),
    )
    .await?;
    let tax = worked.tax;
    // Typed, up to the whole total, shipping and tax included, so an order
    // can be free. (Worked out, it's at most the items and shipping.)
    if discount > subtotal + shipping + tax {
        return Err(AppError::BadRequest(
            "The discount is more than the order comes to, with shipping and tax.".into(),
        ));
    }

    let deposit = clean_deposit(input.deposit.clone().flatten())?;

    if created {
        // The shop's count of the numbers it has given out, or its highest
        // order where that's behind (an older backup restored).
        let highest: i32 = tx
            .scalar(q("SELECT coalesce(max(number), 0) FROM orders WHERE owner_id = $1").bind(me))
            .await?;
        let counted: Option<i32> = tx
            .scalar_opt(q("SELECT last_number FROM order_numbers WHERE owner_id = $1").bind(me))
            .await?;
        let last = highest.max(counted.unwrap_or(0));
        if counted.is_some() {
            tx.run(
                q("UPDATE order_numbers SET last_number = $2 WHERE owner_id = $1")
                    .bind(me)
                    .bind(last + 1),
            )
            .await?;
        } else {
            tx.run(
                q("INSERT INTO order_numbers (owner_id, last_number) VALUES ($1, $2)")
                    .bind(me)
                    .bind(last + 1),
            )
            .await?;
        }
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
    // A new order is ordered today unless it says; a saved one keeps its
    // day unless it says.
    let ordered_on = input.ordered_on.or(created.then(|| at.date_naive()));
    tx.run(
        // A new order has the column's default, Ship, unless one is sent.
        q("UPDATE orders SET address_id = $2, invoice_note = $3, \
           delivery_method = coalesce($4, delivery_method), \
           ordered_on = coalesce($5, ordered_on), billing_address_id = $6, \
           payment_due_on = CASE WHEN $7 THEN $8 ELSE payment_due_on END, \
           deposit_pct = CASE WHEN $9 THEN $10 ELSE deposit_pct END, \
           deposit_fixed = CASE WHEN $9 THEN $11 ELSE deposit_fixed END, \
           valid_until = CASE WHEN $12 THEN $13 ELSE valid_until END WHERE id = $1")
        .bind(id)
        .bind(input.address_id)
        .bind(invoice_note)
        .bind(input.delivery_method)
        .bind(ordered_on)
        // Billing the address it ships to is no billing address of its own.
        .bind(
            input
                .billing_address_id
                .filter(|b| Some(*b) != input.address_id),
        )
        .bind(input.payment_due_on.is_some())
        .bind(input.payment_due_on.flatten())
        .bind(input.deposit.is_some())
        .bind(deposit.pct)
        .bind(deposit.fixed)
        .bind(input.valid_until.is_some())
        .bind(input.valid_until.flatten()),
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
        stock::item_gone(tx, *gone).await?;
        tx.run(q("DELETE FROM order_item_prints WHERE item_id = $1").bind(*gone))
            .await?;
        tx.run(q("DELETE FROM order_items WHERE id = $1").bind(*gone))
            .await?;
    }
    let mut item_ids = Vec::with_capacity(items.len());
    for (n, (i, taxed)) in items.into_iter().zip(taxable).enumerate() {
        let sort_order = n as i32;
        match i.id.filter(|i| kept.contains(i)) {
            Some(item) => {
                item_ids.push((item, taxed));
                tx.run(
                    q(r#"
                    UPDATE order_items SET sort_order = $2, description = $3, model_id = $4,
                                           filament_id = $5, quantity = $6, unit_price = $7,
                                           notes = $8, plates = coalesce($9, plates),
                                           sku = nullif(coalesce($10, sku), ''),
                                           product_option_id =
                                               CASE WHEN $11 THEN $12 ELSE product_option_id END
                    WHERE id = $1
                    "#)
                    .bind(item)
                    .bind(sort_order)
                    .bind(i.description)
                    .bind(i.model_id)
                    .bind(i.filament_id)
                    .bind(i.quantity)
                    .bind(i.unit_price)
                    .bind(i.notes)
                    .bind(i.plates)
                    .bind(i.sku)
                    .bind(i.product_option_id.is_some())
                    .bind(i.product_option_id.flatten()),
                )
                .await?;
                if let Some(on) = i.remember_product {
                    products::remember(tx, me, item, on).await?;
                }
            }
            None => {
                let item = new_id();
                item_ids.push((item, taxed));
                tx.run(
                    q(r#"
                    INSERT INTO order_items (id, order_id, sort_order, description, model_id,
                                             filament_id, quantity, unit_price, notes, plates,
                                             sku, source_item, product_option_id)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
                    "#)
                    .bind(item)
                    .bind(id)
                    .bind(sort_order)
                    .bind(i.description)
                    .bind(i.model_id)
                    .bind(i.filament_id)
                    .bind(i.quantity)
                    .bind(i.unit_price)
                    .bind(i.notes)
                    .bind(i.plates.unwrap_or(1))
                    .bind(i.sku.filter(|s| !s.is_empty()))
                    .bind(i.source_item)
                    .bind(i.product_option_id.flatten()),
                )
                .await?;
            }
        }
    }
    order_tax::keep(tx, id, &worked, &item_ids, at).await?;
    if input.paid {
        let (total, paid) = owed(tx, id).await?;
        if total > paid {
            // Dated by the caller's own calendar where it says, since late
            // in the evening in America the UTC date is already tomorrow.
            let on = input.paid_on.unwrap_or_else(|| at.date_naive());
            insert_payment(
                tx,
                by,
                id,
                PaymentKind::Payment,
                total - paid,
                None,
                on,
                None,
                None,
            )
            .await?;
        }
    }
    settle(tx, id, at).await?;
    details::keep(tx, id, &before).await?;
    invoice_numbers::give(tx, by.shop, id).await?;
    credits::still_held(tx, id, held).await?;
    let mut changes = history::diff(&before, &history::snapshot(tx, id).await?);
    changes.extend(costs::from_products(tx, me, id, sold).await?);
    if created || !changes.is_empty() {
        let action = if created { "created" } else { "changed" };
        history::record(tx, by, "order", id, Some(id), action, changes).await?;
    }
    Ok(())
}

/// The deposit to ask for, checked: a percent or an amount, not both.
fn clean_deposit(d: Option<NewDeposit>) -> AppResult<NewDeposit> {
    let Some(d) = d else {
        return Ok(NewDeposit::default());
    };
    match (d.pct, d.fixed) {
        (Some(p), None) => {
            let p = p.round_dp(2);
            if p <= Decimal::ZERO || p > Decimal::ONE_HUNDRED {
                return Err(AppError::BadRequest(
                    "A deposit is more than 0 and at most 100 percent.".into(),
                ));
            }
            Ok(NewDeposit {
                pct: Some(p),
                fixed: None,
            })
        }
        (None, Some(f)) => {
            let f = money(f, "the deposit")?;
            if f.is_zero() {
                return Err(AppError::BadRequest("A deposit is more than 0.".into()));
            }
            Ok(NewDeposit {
                pct: None,
                fixed: Some(f),
            })
        }
        _ => Err(AppError::BadRequest(
            "A deposit is a percent or an amount: send one of them.".into(),
        )),
    }
}

/// Whether each item is taxed: as sent, or else as it was, or else it is.
async fn taxable_items(
    tx: &mut Tx,
    existing: Option<Uuid>,
    items: &[CleanItem],
) -> AppResult<Vec<bool>> {
    let known: HashMap<Uuid, bool> = match existing {
        Some(id) => tx
            .all::<(Uuid, Option<bool>)>(
                q("SELECT id, taxable FROM order_items WHERE order_id = $1").bind(id),
            )
            .await?
            .into_iter()
            .map(|(i, t)| (i, t.unwrap_or(true)))
            .collect(),
        None => HashMap::new(),
    };
    Ok(items
        .iter()
        .map(|i| {
            i.taxable
                .or_else(|| i.id.and_then(|id| known.get(&id).copied()))
                .unwrap_or(true)
        })
        .collect())
}

fn tax_lines(items: &[CleanItem], taxable: &[bool]) -> Vec<TaxLine> {
    items
        .iter()
        .zip(taxable)
        .map(|(i, t)| TaxLine {
            quantity: i.quantity,
            unit_price: i.unit_price,
            taxable: *t,
        })
        .collect()
}

/// What an order would come to, saving nothing: `existing` is the order
/// being changed, whose own copy of its rate it uses.
pub async fn totals(
    pool: &Db,
    me: Uuid,
    existing: Option<Uuid>,
    input: &NewOrder,
) -> AppResult<OrderTotals> {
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
    let mut tx = pool.begin().await?;
    if let Some(id) = existing {
        let found: Option<Uuid> = tx
            .scalar_opt(
                q("SELECT id FROM orders WHERE id = $1 AND owner_id = $2")
                    .bind(id)
                    .bind(me),
            )
            .await?;
        if found.is_none() {
            return Err(AppError::NotFound("order"));
        }
    }
    if let Some(c) = input.customer_id {
        yours(&mut tx, "customers", me, c, "customer").await?;
    }
    // An address is the order's customer's.
    if let Some(a) = input.address_id {
        let found: Option<Uuid> = tx
            .scalar_opt(
                q("SELECT id FROM customer_addresses WHERE id = $1 AND customer_id = $2")
                    .bind(a)
                    .bind(input.customer_id),
            )
            .await?;
        if found.is_none() {
            return Err(AppError::BadRequest(
                "no such address for that customer".into(),
            ));
        }
    }
    let currency = match input.currency.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(c) => currency(c)?,
        None => default_currency(&mut tx, me).await?,
    };
    let discount = money(input.discount, "a discount")?;
    let shipping = money(input.shipping, "shipping")?;
    let subtotal: Decimal = items
        .iter()
        .map(|i| Decimal::from(i.quantity) * i.unit_price)
        .sum();
    let taxable = taxable_items(&mut tx, existing, &items).await?;
    let (delivery, place) = order_tax::place_of(&mut tx, existing, input).await?;
    let w = order_tax::work_out(
        &mut tx,
        me,
        existing,
        input,
        &tax_lines(&items, &taxable),
        discount,
        shipping,
        &currency,
        place.as_ref(),
    )
    .await?;
    if discount > subtotal + shipping + w.tax {
        return Err(AppError::BadRequest(
            "The discount is more than the order comes to, with shipping and tax.".into(),
        ));
    }
    let (enabled, _) = order_tax::shop_tax(&mut tx, me).await?;
    let suggestion = if enabled {
        let all = order_tax::all_rates(&mut tx, me).await?;
        let buyer = order_tax::buyer(&mut tx, input.customer_id).await?;
        let on = input.ordered_on.unwrap_or_else(|| Utc::now().date_naive());
        Some(order_tax::suggest(
            &all,
            delivery,
            place.as_ref(),
            buyer.as_ref(),
            on,
        ))
    } else {
        None
    };
    let total = subtotal - discount + shipping + w.tax;
    Ok(OrderTotals {
        subtotal,
        discount,
        shipping,
        tax: w.tax,
        tax_included: w.included,
        total,
        before_tax: total - w.tax - w.included,
        tax_mode: w.mode,
        items: taxable
            .iter()
            .enumerate()
            .map(|(n, t)| ItemTotals {
                taxable: *t,
                discount_share: w.shares.as_ref().and_then(|(d, _)| d.get(n).copied()),
                tax_amount: w.shares.as_ref().and_then(|(_, x)| x.get(n).copied()),
            })
            .collect(),
        tax_details: w.details,
        suggestion,
    })
}

pub async fn create(pool: &Db, by: By, input: &NewOrder) -> AppResult<Order> {
    let id = new_id();
    let mut tx = pool.begin().await?;
    write(&mut tx, by, id, input, true).await?;
    tx.commit().await?;
    get(pool, by.shop, id).await
}

pub async fn update(pool: &Db, by: By, id: Uuid, input: &NewOrder) -> AppResult<Order> {
    let mut tx = pool.begin().await?;
    write(&mut tx, by, id, input, false).await?;
    tx.commit().await?;
    get(pool, by.shop, id).await
}

/// Moves the order on (or back), noting why.
pub async fn set_status(
    pool: &Db,
    by: By,
    id: Uuid,
    status: OrderStatus,
    note: Option<&str>,
) -> AppResult<Order> {
    ship(pool, by, id, status, note, None, None, None).await
}

/// Moves the order on, and when it's shipped, with the carrier and
/// tracking number it went with: each left out is kept, and a blank one
/// cleared. What its label cost is its postage, unless it has one.
#[allow(clippy::too_many_arguments)]
pub async fn ship(
    pool: &Db,
    by: By,
    id: Uuid,
    status: OrderStatus,
    note: Option<&str>,
    carrier: Option<&str>,
    tracking: Option<&str>,
    postage: Option<Decimal>,
) -> AppResult<Order> {
    let me = by.shop;
    let note = text(note, "a note", 2000)?;
    if (carrier.is_some() || tracking.is_some() || postage.is_some())
        && status != OrderStatus::Shipped
    {
        return Err(AppError::BadRequest(
            "a carrier, tracking number and postage go with shipped".into(),
        ));
    }
    let postage = postage.map(|p| money(p, "postage")).transpose()?;
    let carrier = carrier
        .map(|c| text(Some(c), "the carrier", 100))
        .transpose()?;
    let tracking = tracking
        .map(|c| text(Some(c), "the tracking number", 200))
        .transpose()?;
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
    if carrier.is_some() || tracking.is_some() {
        let was = history::snapshot(&mut tx, id).await?;
        tx.run(
            q(
                "UPDATE orders SET carrier = CASE WHEN $2 THEN $3 ELSE carrier END, \
                 tracking = CASE WHEN $4 THEN $5 ELSE tracking END WHERE id = $1",
            )
            .bind(id)
            .bind(carrier.is_some())
            .bind(carrier.clone().flatten())
            .bind(tracking.is_some())
            .bind(tracking.clone().flatten()),
        )
        .await?;
        let changes = history::diff(&was, &history::snapshot(&mut tx, id).await?);
        if !changes.is_empty() {
            history::record(&mut tx, by, "order", id, Some(id), "changed", changes).await?;
        }
    }
    if let Some(postage) = postage {
        super::costs::postage_paid(&mut tx, by, id, postage).await?;
    }
    if before != status || note.is_some() {
        let was = history::snapshot(&mut tx, id).await?;
        let at = now();
        tx.run(
            q("UPDATE orders SET status = $2, updated_at = $3 WHERE id = $1")
                .bind(id)
                .bind(status)
                .bind(at),
        )
        .await?;
        record_status(&mut tx, id, status, note.clone(), at).await?;
        details::keep(&mut tx, id, &was).await?;
        let pay_by = invoice_numbers::give(&mut tx, me, id).await?;
        let mut changes = history::change("status", json!(before), json!(status));
        if let Some(on) = pay_by {
            changes.insert("payment_due_on".into(), json!([null, on]));
        }
        if let Some(n) = &note {
            changes.insert("note".into(), json!([null, n]));
        }
        history::record(&mut tx, by, "order", id, Some(id), "status", changes).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Shipped somewhere else (on Etsy): the order ships, with the carrier and
/// tracking number it was sent with unless it has its own.
pub async fn shipped_elsewhere(
    pool: &Db,
    by: By,
    id: Uuid,
    carrier: Option<String>,
    tracking: Option<String>,
) -> AppResult<()> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let before = history::snapshot(&mut tx, id).await?;
    tx.run(
        q(
            "UPDATE orders SET delivery_method = 'ship', carrier = coalesce(carrier, $2), \
           tracking = coalesce(tracking, $3) WHERE id = $1",
        )
        .bind(id)
        .bind(carrier)
        .bind(tracking),
    )
    .await?;
    let changes = history::diff(&before, &history::snapshot(&mut tx, id).await?);
    if !changes.is_empty() {
        history::record(&mut tx, by, "order", id, Some(id), "changed", changes).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Archives an order (or brings it back), hiding it from the lists. Orders
/// are never deleted; one still being made is finished or cancelled first.
pub async fn archive(pool: &Db, by: By, id: Uuid, archived: bool) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let (status, at): (OrderStatus, Option<DateTime<Utc>>) = tx
        .one(q("SELECT status, archived_at FROM orders WHERE id = $1").bind(id))
        .await?;
    if archived
        && !matches!(
            status,
            OrderStatus::Quote
                | OrderStatus::Shipped
                | OrderStatus::Completed
                | OrderStatus::Cancelled
        )
    {
        return Err(AppError::BadRequest(
            "This order is still being made. Finish it or cancel it, then archive it.".into(),
        ));
    }
    if at.is_some() != archived {
        let when = archived.then(now);
        tx.run(
            q("UPDATE orders SET archived_at = $2 WHERE id = $1")
                .bind(id)
                .bind(when),
        )
        .await?;
        let action = if archived { "archived" } else { "unarchived" };
        let changes = history::change("archived_at", json!(at), json!(when));
        history::record(&mut tx, by, "order", id, Some(id), action, changes).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// The item a change to it is about, for its history.
pub(super) async fn item_named(
    tx: &mut Tx,
    item: Uuid,
) -> AppResult<serde_json::Map<String, serde_json::Value>> {
    let description: String = tx
        .scalar(q("SELECT description FROM order_items WHERE id = $1").bind(item))
        .await?;
    let mut m = history::change("item", json!(null), json!(description));
    m.insert("item_id".into(), json!(item));
    Ok(m)
}

/// The order's item, checked to be yours.
pub(super) async fn item_of(tx: &mut Tx, me: Uuid, order: Uuid, item: Uuid) -> AppResult<()> {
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
    by: By,
    order: Uuid,
    item: Uuid,
    input: &LinkOrderPrint,
) -> AppResult<Order> {
    let me = by.shop;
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
    let mut changes = item_named(&mut tx, item).await?;
    changes.insert("print_id".into(), json!([null, input.print_id]));
    changes.insert("pieces".into(), json!([null, input.pieces]));
    history::record(
        &mut tx,
        by,
        "order",
        order,
        Some(order),
        "print_linked",
        changes,
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

/// Marks `pieces` of an item printed by hand, besides the prints counted
/// toward it.
pub async fn set_printed_by_hand(
    pool: &Db,
    by: By,
    order: Uuid,
    item: Uuid,
    input: &MarkPrinted,
) -> AppResult<Order> {
    let me = by.shop;
    if !(0..=MAX_QUANTITY).contains(&input.pieces) {
        return Err(AppError::BadRequest(format!(
            "pieces printed by hand are 0 to {MAX_QUANTITY}"
        )));
    }
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let was: i32 = tx
        .scalar(q("SELECT printed_by_hand FROM order_items WHERE id = $1").bind(item))
        .await?;
    tx.run(
        q("UPDATE order_items SET printed_by_hand = $2 WHERE id = $1")
            .bind(item)
            .bind(input.pieces),
    )
    .await?;
    stock::marked_by_hand(&mut tx, item, input.pieces).await?;
    if was != input.pieces {
        let mut changes = item_named(&mut tx, item).await?;
        changes.insert("printed_by_hand".into(), json!([was, input.pieces]));
        history::record(
            &mut tx,
            by,
            "order",
            order,
            Some(order),
            "printed_by_hand",
            changes,
        )
        .await?;
    }
    tx.commit().await?;
    get(pool, me, order).await
}

pub async fn unlink_print(
    pool: &Db,
    by: By,
    order: Uuid,
    item: Uuid,
    print: Uuid,
) -> AppResult<Order> {
    let me = by.shop;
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
    stock::print_unlinked(&mut tx, item, print).await?;
    let mut changes = item_named(&mut tx, item).await?;
    changes.insert("print_id".into(), json!([print, null]));
    history::record(
        &mut tx,
        by,
        "order",
        order,
        Some(order),
        "print_unlinked",
        changes,
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}
