//! What the places orders come from by themselves (Etsy, WooCommerce) have
//! in common: whose an order is, where it goes and which product was sold.

use crate::{
    db::{Db, insert_ignore, q},
    error::AppResult,
    models::{Address, NewAddress, NewCustomer, NewOrderLine},
    repo::orders,
};
use uuid::Uuid;

pub fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// The text, trimmed, or None when there's nothing in it.
pub fn some(s: &Option<String>) -> Option<String> {
    s.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Who bought something, as the place it was sold says it.
pub struct Buyer {
    /// Their id there; none for a guest.
    pub id: Option<String>,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// The buyer among the shop's customers: the one an earlier order of theirs
/// made, the one with their email, or a new one. `source` is where their id
/// is from.
pub async fn customer(pool: &Db, me: Uuid, source: &str, b: Buyer) -> AppResult<Uuid> {
    if let Some(id) = &b.id {
        let found: Option<Uuid> = pool
            .scalar_opt(
                q(
                    "SELECT customer_id FROM customer_sources WHERE owner_id = $1 \
                     AND source = $2 AND external_id = $3",
                )
                .bind(me)
                .bind(source)
                .bind(id),
            )
            .await?;
        if let Some(found) = found {
            return Ok(found);
        }
    }
    let email = b.email.filter(|e| e.contains('@'));
    // Someone already here with their email is them, rather than a second
    // customer, unless they have another id there: that's another account.
    if let Some(key) = orders::email_key(email.as_deref()) {
        let other = match b.id {
            Some(_) => {
                "AND NOT EXISTS (SELECT 1 FROM customer_sources s \
                 WHERE s.customer_id = c.id AND s.source = $3)"
            }
            // A guest is whoever has the email.
            None => "",
        };
        let mut find = q(format!(
            "SELECT id FROM customers c WHERE owner_id = $1 AND lower(trim(email)) = $2 \
             {other} ORDER BY created_at LIMIT 1"
        ))
        .bind(me)
        .bind(key);
        if b.id.is_some() {
            find = find.bind(source);
        }
        let found: Option<Uuid> = pool.scalar_opt(find).await?;
        if let Some(found) = found {
            if let Some(id) = &b.id {
                remember(pool, me, found, source, id).await?;
            }
            return Ok(found);
        }
    }
    let c = orders::create_customer(
        pool,
        me,
        &NewCustomer {
            name: clip(&b.name, 200),
            email: email.map(|e| clip(&e, 320)),
            phone: b.phone.map(|p| clip(&p, 50)),
            notes: None,
            addresses: vec![],
            kind: None,
            company: None,
            tags: None,
            tax: None,
            payment_days: None,
        },
    )
    .await?;
    if let Some(id) = b.id {
        remember(pool, me, c.id, source, &id).await?;
    }
    Ok(c.id)
}

/// Keeps the buyer's id on the customer, so their next order finds them.
async fn remember(pool: &Db, me: Uuid, customer: Uuid, source: &str, id: &str) -> AppResult<()> {
    pool.run(
        q(insert_ignore(
            pool.backend(),
            "INSERT INTO customer_sources (owner_id, source, external_id, customer_id) \
             VALUES ($1, $2, $3, $4)",
        ))
        .bind(me)
        .bind(source)
        .bind(id)
        .bind(customer),
    )
    .await?;
    Ok(())
}

/// Where an order goes, as the place it was sold says it.
#[derive(Default)]
pub struct Place {
    /// Who it's addressed to.
    pub name: Option<String>,
    pub line1: Option<String>,
    pub line2: Option<String>,
    pub city: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    /// Two letters.
    pub country: Option<String>,
}

/// The place among the customer's addresses, added when it's new and named
/// after `label`. Every line counts, so "Apt 5" is never taken for a saved
/// "Apt 2", and so does who it goes to.
pub async fn address(
    pool: &Db,
    me: Uuid,
    customer: Uuid,
    label: &str,
    p: Place,
) -> AppResult<Option<Uuid>> {
    let Some(line1) = p.line1 else {
        return Ok(None);
    };
    let c = orders::customer(pool, me, customer).await?;
    // Kept only when it isn't the customer, as an address's recipient is.
    let recipient = p
        .name
        .map(|n| clip(&n, 200))
        .filter(|n| !n.eq_ignore_ascii_case(c.name.trim()));
    let wanted = NewAddress {
        label: String::new(),
        recipient,
        line1: clip(&line1, 200),
        line2: p.line2.map(|l| clip(&l, 200)),
        city: p.city.map(|l| clip(&l, 100)),
        region: p.region.map(|l| clip(&l, 100)),
        postal_code: p.postal_code.map(|l| clip(&l, 30)),
        country: p.country.as_ref().map(|l| clip(l, 100)),
        country_code: p
            .country
            .filter(|c| c.len() == 2 && c.chars().all(|x| x.is_ascii_alphabetic())),
        ..Default::default()
    };
    let same = |a: &Address| {
        let eq = |x: Option<&str>, y: Option<&str>| {
            x.map(str::trim)
                .unwrap_or_default()
                .eq_ignore_ascii_case(y.map(str::trim).unwrap_or_default())
        };
        eq(Some(&a.line1), Some(&wanted.line1))
            && eq(a.line2.as_deref(), wanted.line2.as_deref())
            && eq(a.city.as_deref(), wanted.city.as_deref())
            && eq(a.region.as_deref(), wanted.region.as_deref())
            && eq(a.postal_code.as_deref(), wanted.postal_code.as_deref())
            && eq(a.country.as_deref(), wanted.country.as_deref())
            && eq(a.recipient.as_deref(), wanted.recipient.as_deref())
    };
    if let Some(a) = c.addresses.iter().find(|a| same(a)) {
        return Ok(Some(a.id));
    }
    let label = match c.addresses.len() {
        0 => label.to_string(),
        n => format!("{label} {}", n + 1),
    };
    let c = orders::add_address(
        pool,
        me,
        customer,
        &NewAddress {
            label,
            ..wanted.clone()
        },
    )
    .await?;
    Ok(c.addresses.iter().find(|a| same(a)).map(|a| a.id))
}

/// Sells an item from the shop's product it is, if it's one: how it's
/// printed comes from the product, its name and price stay the sale's.
pub async fn sell(pool: &Db, me: Uuid, i: &mut NewOrderLine) -> AppResult<()> {
    let found = orders::sold_as(pool, me, i.source_item.as_deref(), i.sku.as_deref()).await?;
    let Some(p) = found else { return Ok(()) };
    i.product_option_id = Some(Some(p.option_id));
    i.model_id = p.model_id;
    i.filament_id = p.filament_id;
    i.plates = Some(p.plates);
    i.sku = i.sku.take().or(p.sku);
    Ok(())
}

/// Remembers how far along the order was where it came from when it was last
/// moved on.
pub async fn note_state(pool: &Db, me: Uuid, id: Uuid, state: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE orders SET etsy_state = $3 WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(state),
    )
    .await?;
    Ok(())
}
