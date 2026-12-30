//! Adding many orders at once, read from another shop's file: each with
//! its customer, items and payment.

use super::{By, customers, products, write, *};
use crate::models::{
    CustomersImported, ImportCustomers, ImportOrder, ImportOrders, OrdersImported, SkippedCustomer,
    SkippedOrder,
};

/// The most customers one import takes.
const MAX_CUSTOMERS: usize = 5000;
/// The most orders one import takes.
const MAX_ORDERS: usize = 1000;

/// What was wrong with one of the list, saying which.
fn at_row(what: &str, row: usize, name: &str, e: AppError) -> AppError {
    match e {
        AppError::BadRequest(m) => {
            let name = name.trim();
            let name = if name.is_empty() {
                String::new()
            } else {
                format!(" ({})", name.chars().take(60).collect::<String>())
            };
            AppError::BadRequest(format!("{what} {row}{name}: {m}"))
        }
        e => e,
    }
}

type Key = (&'static str, String, String);

/// Who a customer is to an import: by their email; without one, by their
/// name and phone; with neither, by their name. One with an email is never
/// matched by anything else, so a namesake isn't taken for them.
fn key(name: &str, email: Option<&str>, phone: Option<&str>) -> Key {
    let name = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if let Some(e) = email_key(email) {
        ("email", e, String::new())
    } else if let Some(p) = phone_key(phone) {
        ("phone", p, name)
    } else {
        ("name", name, String::new())
    }
}

/// Every customer there, by each way a row may name them.
async fn known(pool: &Db, me: Uuid) -> AppResult<HashMap<Key, Option<Uuid>>> {
    let mut seen = HashMap::new();
    let there: Vec<(Uuid, String, Option<String>, Option<String>)> = pool
        .all(
            q("SELECT id, name, email, phone FROM customers WHERE owner_id = $1 ORDER BY id")
                .bind(me),
        )
        .await?;
    for (id, name, email, phone) in &there {
        for k in [
            key(name, email.as_deref(), phone.as_deref()),
            key(name, None, phone.as_deref()),
            key(name, None, None),
        ] {
            seen.entry(k).or_insert(Some(*id));
        }
    }
    Ok(seen)
}

/// Adds many customers, or with `check` only says what would happen. Ones
/// already there are left out and listed; one that's wrong adds none.
pub async fn import_customers(
    pool: &Db,
    me: Uuid,
    input: &ImportCustomers,
) -> AppResult<CustomersImported> {
    if input.customers.is_empty() {
        return Err(AppError::BadRequest("there are no customers to add".into()));
    }
    if input.customers.len() > MAX_CUSTOMERS {
        return Err(AppError::BadRequest(format!(
            "an import takes at most {MAX_CUSTOMERS} customers; split the file"
        )));
    }
    let mut seen = known(pool, me).await?;
    let mut add = vec![];
    let mut skipped = vec![];
    for (i, c) in input.customers.iter().enumerate() {
        let named = if c.name.trim().is_empty() {
            c.company.as_deref().unwrap_or_default()
        } else {
            &c.name
        };
        let (c, addresses) =
            customers::clean_new(c).map_err(|e| at_row("customer", i + 1, named, e))?;
        let key = key(&c.name, c.email.as_deref(), c.phone.as_deref());
        if let Some(id) = seen.get(&key) {
            skipped.push(SkippedCustomer {
                row: i + 1,
                name: c.name,
                on: key.0.into(),
                customer_id: *id,
            });
            continue;
        }
        seen.insert(key, None);
        add.push((c, addresses));
    }
    let created = add.len();
    if !input.check {
        let mut tx = pool.begin().await?;
        for (c, addresses) in add {
            customers::insert_customer(&mut tx, me, c, addresses).await?;
        }
        tx.commit().await?;
    }
    Ok(CustomersImported { created, skipped })
}

/// An order's number elsewhere, as it's compared.
fn reference(r: Option<&str>) -> Option<String> {
    r.map(|r| r.trim().to_lowercase()).filter(|r| !r.is_empty())
}

/// The order as adding one takes it, without its customer.
fn as_new(source: &str, o: &ImportOrder) -> NewOrder {
    NewOrder {
        customer_id: None,
        address_id: None,
        billing_address_id: None,
        status: Some(o.status.unwrap_or(OrderStatus::Confirmed)),
        source: Some(source.into()),
        external_ref: o.number.clone(),
        currency: o.currency.clone(),
        discount: o.discount,
        shipping: o.shipping,
        tax: Some(o.tax),
        tax_details: None,
        ordered_on: o.ordered_on,
        due_date: None,
        payment_due_on: None,
        valid_until: None,
        deposit: None,
        delivery_method: None,
        paid: o.paid,
        paid_on: o.paid_on.or(o.ordered_on),
        carrier: o.carrier.clone(),
        tracking: o.tracking.clone(),
        notes: o.notes.clone(),
        invoice_note: None,
        items: o
            .items
            .iter()
            .map(|i| NewOrderLine {
                id: None,
                description: i.description.clone(),
                model_id: None,
                filament_id: None,
                quantity: i.quantity,
                plates: None,
                unit_price: i.unit_price,
                notes: None,
                taxable: None,
                sku: i.sku.clone(),
                product_option_id: None,
                remember_product: None,
                source_item: None,
            })
            .collect(),
        version: None,
    }
}

/// Adds many orders, oldest first, or with `check` only says what would
/// happen. An order already in from the same place is left out and listed;
/// one that's wrong adds none, nor any customer.
pub async fn import_orders(pool: &Db, by: By, input: &ImportOrders) -> AppResult<OrdersImported> {
    let me = by.shop;
    let source = text(Some(&input.source), "where they came from", 200)?.ok_or_else(|| {
        AppError::BadRequest("say where the orders came from, such as Shopify".into())
    })?;
    // Spelled as Etsy's and WooCommerce's own orders are, so reading them
    // finds these too.
    let source = [crate::etsy::SOURCE, crate::woo::SOURCE]
        .into_iter()
        .find(|s| source.eq_ignore_ascii_case(s))
        .map_or(source, Into::into);
    if input.orders.is_empty() {
        return Err(AppError::BadRequest("there are no orders to add".into()));
    }
    if input.orders.len() > MAX_ORDERS {
        return Err(AppError::BadRequest(format!(
            "an import takes at most {MAX_ORDERS} orders; split the file"
        )));
    }
    let there: Vec<(Uuid, String, String)> = pool
        .all(
            q("SELECT id, external_ref, source FROM orders \
               WHERE owner_id = $1 AND external_ref IS NOT NULL AND source IS NOT NULL")
            .bind(me),
        )
        .await?;
    let mut seen: HashMap<String, Option<Uuid>> = there
        .into_iter()
        .filter(|(_, _, s)| s.trim().to_lowercase() == source.to_lowercase())
        .filter_map(|(id, r, _)| Some((reference(Some(&r))?, Some(id))))
        .collect();
    let mut people = known(pool, me).await?;
    let mut by_sku: HashMap<String, Option<products::SoldAs>> = HashMap::new();
    let mut skipped = vec![];
    let mut add = vec![];
    let mut new_customers = 0;
    for (i, o) in input.orders.iter().enumerate() {
        let row = i + 1;
        let number = o.number.as_deref().unwrap_or_default().trim();
        if let Some(r) = reference(o.number.as_deref()) {
            if let Some(id) = seen.get(&r) {
                skipped.push(SkippedOrder {
                    row,
                    number: number.into(),
                    order_id: *id,
                });
                continue;
            }
            seen.insert(r, None);
        }
        let wrong = |e| at_row("order", row, number, e);
        let mut order = as_new(&source, o);
        write::check_new(&order).map_err(wrong)?;
        if let Some(c) = &o.customer {
            let (c, _) = customers::clean_new(c).map_err(wrong)?;
            if let std::collections::hash_map::Entry::Vacant(v) =
                people.entry(key(&c.name, c.email.as_deref(), c.phone.as_deref()))
            {
                v.insert(None);
                new_customers += 1;
            }
        }
        for item in &mut order.items {
            let Some(sku) = item.sku.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !by_sku.contains_key(sku) {
                let found = products::sold_as(pool, me, None, Some(sku)).await?;
                by_sku.insert(sku.into(), found);
            }
            if let Some(Some(p)) = by_sku.get(sku) {
                item.product_option_id = Some(Some(p.option_id));
                item.model_id = p.model_id;
                item.filament_id = p.filament_id;
                item.plates = Some(p.plates);
            }
        }
        add.push((row, o, order));
    }
    let said = OrdersImported {
        created: add.len(),
        new_customers,
        skipped,
    };
    if input.check || add.is_empty() {
        return Ok(said);
    }
    // Order numbers then follow the days they were ordered; ones without a
    // day come last.
    add.sort_by_key(|(_, _, o)| (o.ordered_on.is_none(), o.ordered_on));
    let mut tx = pool.begin().await?;
    for (row, o, mut order) in add {
        let number = o.number.as_deref().unwrap_or_default();
        let done: AppResult<()> = async {
            if let Some(c) = &o.customer {
                let (id, address) = customer_of(&mut tx, me, &mut people, c).await?;
                order.customer_id = Some(id);
                order.address_id = address;
            }
            let id = new_id();
            write::write(&mut tx, by, id, &order, true).await?;
            // It didn't ship just now, and the file doesn't say when.
            tx.run(q("UPDATE orders SET shipped_at = NULL WHERE id = $1").bind(id))
                .await?;
            Ok(())
        }
        .await;
        done.map_err(|e| at_row("order", row, number, e))?;
    }
    tx.commit().await?;
    Ok(said)
}

/// The order's customer, added when they're new, and the address it goes
/// to among theirs, added when that is.
async fn customer_of(
    tx: &mut Tx,
    me: Uuid,
    people: &mut HashMap<Key, Option<Uuid>>,
    c: &NewCustomer,
) -> AppResult<(Uuid, Option<Uuid>)> {
    let (c, addresses) = customers::clean_new(c)?;
    let key = key(&c.name, c.email.as_deref(), c.phone.as_deref());
    let id = match people.get(&key) {
        Some(Some(id)) => *id,
        _ => {
            let id = customers::insert_customer(tx, me, c, vec![]).await?;
            people.insert(key, Some(id));
            id
        }
    };
    let Some(a) = addresses.into_iter().next() else {
        return Ok((id, None));
    };
    let address = customers::same_or_new_address(tx, id, a).await?;
    Ok((id, Some(address)))
}
