//! Customers and their addresses.

use super::{By, history, *};
use crate::db::insert_ignore;
use crate::models::{
    CustomerTax, CustomerTaxStatus, CustomersImported, ExemptReason, ImportCustomers,
    SkippedCustomer,
};

#[derive(sqlx::FromRow)]
struct CustomerRow {
    id: Uuid,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
    created_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    kind: Option<CustomerKind>,
    company: Option<String>,
    tax_status: Option<CustomerTaxStatus>,
    exempt_reason: Option<ExemptReason>,
    exempt_region: Option<String>,
    exempt_certificate: Option<String>,
    exempt_until: Option<NaiveDate>,
    tax_id: Option<String>,
    payment_days: Option<i32>,
}

const CUSTOMER_COLUMNS: &str = "id, name, email, phone, notes, created_at, archived_at, kind, \
     company, tax_status, exempt_reason, exempt_region, exempt_certificate, exempt_until, tax_id, \
     payment_days";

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

/// An email as it's compared: trimmed, in lower case; None when empty.
pub(crate) fn email_key(e: Option<&str>) -> Option<String> {
    e.map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty())
}

/// A phone number as it's compared: its digits, when there are at least 7
/// (fewer can't tell people apart).
pub(crate) fn phone_key(p: Option<&str>) -> Option<String> {
    let d: String = p?.chars().filter(char::is_ascii_digit).collect();
    (d.len() >= 7).then_some(d)
}

/// Your customers who may be the one described: the same email, phone or
/// name. Strongest first: email, then phone, then name alone.
pub async fn customer_matches(
    pool: &Db,
    me: Uuid,
    f: &CustomerMatchQuery,
) -> AppResult<Vec<CustomerMatch>> {
    let email = email_key(f.email.as_deref());
    let phone = phone_key(f.phone.as_deref());
    let name = f
        .name
        .as_deref()
        .map(|n| {
            n.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|n| !n.is_empty());
    if email.is_none() && phone.is_none() && name.is_none() {
        return Ok(vec![]);
    }
    // Those said not to be the one being changed.
    let apart: HashSet<Uuid> = match f.except {
        Some(id) => pool
            .all::<(Uuid, Uuid)>(
                q("SELECT a, b FROM customer_not_same WHERE owner_id = $1 AND (a = $2 OR b = $2)")
                    .bind(me)
                    .bind(id),
            )
            .await?
            .into_iter()
            .map(|(a, b)| if a == id { b } else { a })
            .collect(),
        None => HashSet::new(),
    };
    let mut out: Vec<(u8, CustomerMatch)> = customers(pool, me)
        .await?
        .into_iter()
        .filter(|c| Some(c.id) != f.except && !apart.contains(&c.id))
        .filter_map(|c| {
            let mut on = vec![];
            let mut score = 0;
            if email.is_some() && email_key(c.email.as_deref()) == email {
                on.push("email".to_string());
                score += 4;
            }
            if phone.is_some() && phone_key(c.phone.as_deref()) == phone {
                on.push("phone".to_string());
                score += 2;
            }
            if name.is_some()
                && Some(
                    c.name
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase(),
                ) == name
            {
                on.push("name".to_string());
                score += 1;
            }
            (score > 0).then_some((score, CustomerMatch { customer: c, on }))
        })
        .collect();
    // Best first; the list was by name, and the sort keeps that order.
    out.sort_by_key(|m| std::cmp::Reverse(m.0));
    Ok(out.into_iter().map(|(_, m)| m).collect())
}

/// Merges `from` into `id`: their orders, addresses and ids elsewhere (such
/// as Etsy's) move to `id`, which takes their email and phone where it has
/// none and their notes after its own; then `from` is removed. Orders past
/// Quote keep the details their invoices show.
pub async fn merge_customers(pool: &Db, by: By, id: Uuid, from: Uuid) -> AppResult<Customer> {
    let me = by.shop;
    if id == from {
        return Err(AppError::BadRequest(
            "a customer can't be merged into themselves".into(),
        ));
    }
    let keep = customer(pool, me, id).await?;
    let gone = customer(pool, me, from).await?;
    let mut tx = pool.begin().await?;
    let moved = tx
        .run(
            q("UPDATE orders SET customer_id = $1 WHERE customer_id = $2 AND owner_id = $3")
                .bind(id)
                .bind(from)
                .bind(me),
        )
        .await?;
    // Their addresses come along; where orders ship and bill by default
    // stays the kept customer's.
    tx.run(
        q(
            "UPDATE customer_addresses SET customer_id = $1, ships_default = FALSE, \
           bills_default = FALSE WHERE customer_id = $2",
        )
        .bind(id)
        .bind(from),
    )
    .await?;
    tx.run(
        q("UPDATE customer_sources SET customer_id = $1 WHERE customer_id = $2 AND owner_id = $3")
            .bind(id)
            .bind(from)
            .bind(me),
    )
    .await?;
    // Their tags too, each once.
    let mut tags = keep.tags.clone();
    for t in &gone.tags {
        if !tags.iter().any(|k| k.to_lowercase() == t.to_lowercase()) {
            tags.push(t.clone());
        }
    }
    set_tags(&mut tx, me, id, &tags).await?;
    let filled = |a: &Option<String>, b: &Option<String>| {
        a.clone()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| b.clone().filter(|v| !v.trim().is_empty()))
    };
    let notes = match (
        keep.notes
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty()),
        gone.notes
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty()),
    ) {
        (Some(a), Some(b)) if a != b => Some(format!("{a}\n\n{b}")),
        (a, b) => a.or(b).map(str::to_string),
    };
    tx.run(
        q(
            "UPDATE customers SET email = $2, phone = $3, notes = $4, payment_days = $5 \
           WHERE id = $1",
        )
        .bind(id)
        .bind(filled(&keep.email, &gone.email))
        .bind(filled(&keep.phone, &gone.phone))
        .bind(notes)
        .bind(keep.payment_days.or(gone.payment_days)),
    )
    .await?;
    tx.run(
        q("DELETE FROM customers WHERE id = $1 AND owner_id = $2")
            .bind(from)
            .bind(me),
    )
    .await?;
    let mut changes = serde_json::Map::new();
    changes.insert("from".into(), serde_json::json!(gone.name));
    changes.insert("orders".into(), serde_json::json!(moved));
    history::record(&mut tx, by, "customer", id, None, "merged", changes).await?;
    tx.commit().await?;
    customer(pool, me, id).await
}

/// Says two customers aren't the same person, so neither is offered as
/// the other's duplicate again.
pub async fn not_same(pool: &Db, me: Uuid, id: Uuid, other: Uuid) -> AppResult<()> {
    if id == other {
        return Err(AppError::BadRequest("that's the same customer".into()));
    }
    customer(pool, me, id).await?;
    customer(pool, me, other).await?;
    let (a, b) = if id < other { (id, other) } else { (other, id) };
    pool.run(
        q(insert_ignore(
            pool.backend(),
            "INSERT INTO customer_not_same (owner_id, a, b) VALUES ($1, $2, $3)",
        ))
        .bind(me)
        .bind(a)
        .bind(b),
    )
    .await?;
    Ok(())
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
    /// Paid less refunded, leaving out what was voided.
    #[sqlx(try_from = "OptDec")]
    paid: Option<Decimal>,
    /// What its credit notes took back.
    #[sqlx(try_from = "OptDec")]
    credited: Option<Decimal>,
    ordered_on: Option<NaiveDate>,
    created_at: DateTime<Utc>,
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
               o.discount, o.shipping, o.tax,
               (SELECT sum(CASE WHEN p.kind = 'refund' THEN -p.amount ELSE p.amount END)
                FROM order_payments p
                WHERE p.order_id = o.id AND p.voided_at IS NULL) AS paid,
               (SELECT sum(c.money) FROM order_credits c WHERE c.order_id = o.id) AS credited,
               o.ordered_on, o.created_at
        FROM orders o
        WHERE o.owner_id = $1 AND o.customer_id IS NOT NULL
          AND ($2 IS NULL OR o.customer_id = $2)
        "#)
            .bind(me)
            .bind(one),
        )
        .await?;
    let mut tags = tags_of(pool, me, one).await?;
    let mut addresses: HashMap<Uuid, Vec<Address>> = HashMap::new();
    for a in addresses_of(pool, me, one, &[], false).await? {
        addresses.entry(a.customer_id).or_default().push(a);
    }
    let mut count: HashMap<Uuid, i64> = HashMap::new();
    let mut spent: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    let mut paid: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    let mut owed: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    let mut open: HashMap<Uuid, i64> = HashMap::new();
    let mut last: HashMap<Uuid, NaiveDate> = HashMap::new();
    for o in totals {
        *count.entry(o.customer_id).or_default() += 1;
        if matches!(o.status, OrderStatus::Quote | OrderStatus::Cancelled) {
            continue;
        }
        // As an order's own net_total: the items, less the discount, plus
        // shipping and tax, less what its credit notes took back.
        let total = (o.items.unwrap_or_default() - o.discount + o.shipping + o.tax
            - o.credited.unwrap_or_default())
        .round_dp(2);
        let got = o.paid.unwrap_or_default().round_dp(2);
        *spent
            .entry(o.customer_id)
            .or_default()
            .entry(o.currency.clone())
            .or_default() += total;
        *paid
            .entry(o.customer_id)
            .or_default()
            .entry(o.currency.clone())
            .or_default() += got;
        // Each order on its own: one paid too much doesn't make up for
        // another still owed.
        if total > got {
            *owed
                .entry(o.customer_id)
                .or_default()
                .entry(o.currency)
                .or_default() += total - got;
        }
        if !matches!(o.status, OrderStatus::Shipped | OrderStatus::Completed) {
            *open.entry(o.customer_id).or_default() += 1;
        }
        let on = o.ordered_on.unwrap_or_else(|| o.created_at.date_naive());
        let latest = last.entry(o.customer_id).or_insert(on);
        *latest = (*latest).max(on);
    }
    Ok(rows
        .into_iter()
        .map(|r| Customer {
            order_count: count.get(&r.id).copied().unwrap_or(0),
            spent: spent.remove(&r.id).unwrap_or_default(),
            paid: paid.remove(&r.id).unwrap_or_default(),
            owed: owed.remove(&r.id).unwrap_or_default(),
            open_orders: open.get(&r.id).copied().unwrap_or(0),
            last_ordered_on: last.get(&r.id).copied(),
            id: r.id,
            name: r.name,
            kind: r.kind.unwrap_or_default(),
            company: r.company,
            email: r.email,
            phone: r.phone,
            addresses: addresses.remove(&r.id).unwrap_or_default(),
            tags: tags.remove(&r.id).unwrap_or_default(),
            tax: CustomerTax {
                status: r.tax_status.unwrap_or_default(),
                exempt_reason: r.exempt_reason,
                exempt_region: r.exempt_region,
                exempt_certificate: r.exempt_certificate,
                exempt_until: r.exempt_until,
                tax_id: r.tax_id,
            },
            payment_days: r.payment_days,
            notes: r.notes,
            created_at: r.created_at,
            archived_at: r.archived_at,
        })
        .collect())
}

struct CleanCustomer {
    name: String,
    /// None keeps the kind and company a customer has.
    kind: Option<CustomerKind>,
    company: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
    /// None keeps the tags a customer has.
    tags: Option<Vec<String>>,
    /// None keeps the tax a customer has.
    tax: Option<CustomerTax>,
    /// None keeps the days a customer has to pay.
    payment_days: Option<Option<i32>>,
}

/// A customer's tax as it's kept: an exemption only for an exempt
/// customer, who needs a reason; a tax ID for a reverse-charge one.
fn clean_tax(input: Option<&CustomerTax>) -> AppResult<Option<CustomerTax>> {
    let Some(t) = input else { return Ok(None) };
    let tax_id = text(t.tax_id.as_deref(), "a tax ID", 200)?;
    Ok(Some(match t.status {
        CustomerTaxStatus::Exempt => CustomerTax {
            status: t.status,
            exempt_reason: Some(t.exempt_reason.ok_or_else(|| {
                AppError::BadRequest("Say why the customer is tax exempt.".into())
            })?),
            exempt_region: text(t.exempt_region.as_deref(), "the exemption's region", 200)?,
            exempt_certificate: text(t.exempt_certificate.as_deref(), "a certificate number", 200)?,
            exempt_until: t.exempt_until,
            tax_id,
        },
        _ => {
            if t.status == CustomerTaxStatus::ReverseCharge && tax_id.is_none() {
                return Err(AppError::BadRequest(
                    "A reverse-charge customer needs their VAT number.".into(),
                ));
            }
            CustomerTax {
                status: t.status,
                tax_id,
                ..CustomerTax::default()
            }
        }
    }))
}

/// Saves a customer's tax.
async fn set_tax(tx: &mut Tx, id: Uuid, t: &CustomerTax) -> AppResult<()> {
    tx.run(
        q(
            "UPDATE customers SET tax_status = $2, exempt_reason = $3, exempt_region = $4, \
           exempt_certificate = $5, exempt_until = $6, tax_id = $7 WHERE id = $1",
        )
        .bind(id)
        .bind(t.status)
        .bind(t.exempt_reason)
        .bind(t.exempt_region.as_deref())
        .bind(t.exempt_certificate.as_deref())
        .bind(t.exempt_until)
        .bind(t.tax_id.as_deref()),
    )
    .await?;
    Ok(())
}

/// Tags trimmed, empty ones dropped, and each once whatever its case,
/// as first spelled.
fn clean_tags(input: Option<&Vec<String>>) -> AppResult<Option<Vec<String>>> {
    let Some(input) = input else { return Ok(None) };
    let mut out: Vec<String> = Vec::new();
    for t in input {
        let Some(t) = text(Some(t), "a tag", 40)? else {
            continue;
        };
        if !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    if out.len() > 20 {
        return Err(AppError::BadRequest(
            "a customer can have at most 20 tags".into(),
        ));
    }
    Ok(Some(out))
}

/// Each customer's tags, in alphabetical order whatever their case.
async fn tags_of(pool: &Db, me: Uuid, one: Option<Uuid>) -> AppResult<HashMap<Uuid, Vec<String>>> {
    let rows: Vec<(Uuid, String)> = pool
        .all(
            q("SELECT customer_id, tag FROM customer_tags \
               WHERE owner_id = $1 AND ($2 IS NULL OR customer_id = $2)")
            .bind(me)
            .bind(one),
        )
        .await?;
    let mut out: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (id, tag) in rows {
        out.entry(id).or_default().push(tag);
    }
    for list in out.values_mut() {
        list.sort_by_key(|t| t.to_lowercase());
    }
    Ok(out)
}

/// Replaces a customer's tags.
async fn set_tags(tx: &mut Tx, me: Uuid, id: Uuid, tags: &[String]) -> AppResult<()> {
    tx.run(q("DELETE FROM customer_tags WHERE customer_id = $1").bind(id))
        .await?;
    for t in tags {
        tx.run(
            q("INSERT INTO customer_tags (owner_id, customer_id, tag) VALUES ($1, $2, $3)")
                .bind(me)
                .bind(id)
                .bind(t),
        )
        .await?;
    }
    Ok(())
}

fn clean_customer(input: &NewCustomer) -> AppResult<CleanCustomer> {
    let company = match input.kind {
        Some(CustomerKind::Business) => Some(
            text(input.company.as_deref(), "the business's name", 200)?
                .ok_or_else(|| AppError::BadRequest("a business needs its name".into()))?,
        ),
        _ => None,
    };
    // A business with no one in particular to deal with goes by its name.
    let name = text(Some(&input.name), "a name", 200)?
        .or_else(|| company.clone())
        .ok_or_else(|| AppError::BadRequest("a customer needs a name".into()))?;
    Ok(CleanCustomer {
        name,
        kind: input.kind,
        company,
        email: text(input.email.as_deref(), "an email address", 320)?,
        phone: text(input.phone.as_deref(), "a phone number", 100)?,
        notes: text(input.notes.as_deref(), "notes", 5000)?,
        tags: clean_tags(input.tags.as_ref())?,
        tax: clean_tax(input.tax.as_ref())?,
        payment_days: input
            .payment_days
            .map(invoice_numbers::payment_days)
            .transpose()?,
    })
}

pub async fn create_customer(pool: &Db, me: Uuid, input: &NewCustomer) -> AppResult<Customer> {
    let (c, addresses) = clean_new(input)?;
    let mut tx = pool.begin().await?;
    let id = insert_customer(&mut tx, me, c, addresses).await?;
    tx.commit().await?;
    customer(pool, me, id).await
}

/// A customer to add and their addresses, checked.
fn clean_new(input: &NewCustomer) -> AppResult<(CleanCustomer, Vec<CleanAddress>)> {
    let c = clean_customer(input)?;
    let addresses = input
        .addresses
        .iter()
        .map(clean_address)
        .collect::<AppResult<Vec<_>>>()?;
    Ok((c, addresses))
}

/// The most customers one import takes.
const MAX_IMPORT: usize = 5000;

/// Who a customer is to an import: by their email; without one, by their
/// name and phone; with neither, by their name. One with an email is never
/// matched by anything else, so a namesake isn't left out.
fn import_key(
    name: &str,
    email: Option<&str>,
    phone: Option<&str>,
) -> (&'static str, String, String) {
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
    if input.customers.len() > MAX_IMPORT {
        return Err(AppError::BadRequest(format!(
            "an import takes at most {MAX_IMPORT} customers; split the file"
        )));
    }
    // Everyone there, by each way a row may name them.
    let mut seen: HashMap<(&'static str, String, String), Option<Uuid>> = HashMap::new();
    let there: Vec<(Uuid, String, Option<String>, Option<String>)> = pool
        .all(
            q("SELECT id, name, email, phone FROM customers WHERE owner_id = $1 ORDER BY id")
                .bind(me),
        )
        .await?;
    for (id, name, email, phone) in &there {
        for key in [
            import_key(name, email.as_deref(), phone.as_deref()),
            import_key(name, None, phone.as_deref()),
            import_key(name, None, None),
        ] {
            seen.entry(key).or_insert(Some(*id));
        }
    }
    let mut add = vec![];
    let mut skipped = vec![];
    for (i, c) in input.customers.iter().enumerate() {
        let (c, addresses) = clean_new(c).map_err(|e| match e {
            AppError::BadRequest(m) => {
                let name = [Some(c.name.as_str()), c.company.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(str::trim)
                    .find(|n| !n.is_empty())
                    .map(|n| format!(" ({})", n.chars().take(60).collect::<String>()))
                    .unwrap_or_default();
                AppError::BadRequest(format!("customer {}{name}: {m}", i + 1))
            }
            e => e,
        })?;
        let key = import_key(&c.name, c.email.as_deref(), c.phone.as_deref());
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
            insert_customer(&mut tx, me, c, addresses).await?;
        }
        tx.commit().await?;
    }
    Ok(CustomersImported { created, skipped })
}

async fn insert_customer(
    tx: &mut Tx,
    me: Uuid,
    c: CleanCustomer,
    addresses: Vec<CleanAddress>,
) -> AppResult<Uuid> {
    let id = new_id();
    let at = now();
    tx.run(
        q(r#"
        INSERT INTO customers (id, owner_id, name, email, phone, notes, created_at, updated_at,
                               kind, company, payment_days)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9, $10)
        "#)
        .bind(id)
        .bind(me)
        .bind(c.name)
        .bind(c.email)
        .bind(c.phone)
        .bind(c.notes)
        .bind(at)
        .bind(c.kind.unwrap_or_default())
        .bind(c.company)
        .bind(c.payment_days.flatten()),
    )
    .await?;
    for a in addresses {
        insert_address(tx, id, a).await?;
    }
    set_tags(tx, me, id, c.tags.as_deref().unwrap_or_default()).await?;
    if let Some(t) = &c.tax {
        set_tax(tx, id, t).await?;
    }
    Ok(id)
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
    let mut tx = pool.begin().await?;
    tx.run(
        q(r#"
        UPDATE customers SET name = $3, email = $4, phone = $5, notes = $6, updated_at = $7,
                             kind = coalesce($8, kind),
                             company = CASE WHEN $8 IS NULL THEN company ELSE $9 END,
                             payment_days = CASE WHEN $10 THEN $11 ELSE payment_days END
        WHERE id = $1 AND owner_id = $2
        "#)
        .bind(id)
        .bind(me)
        .bind(c.name)
        .bind(c.email)
        .bind(c.phone)
        .bind(c.notes)
        .bind(now())
        .bind(c.kind)
        .bind(c.company)
        .bind(c.payment_days.is_some())
        .bind(c.payment_days.flatten()),
    )
    .await?;
    if let Some(tags) = &c.tags {
        set_tags(&mut tx, me, id, tags).await?;
    }
    if let Some(t) = &c.tax {
        set_tax(&mut tx, id, t).await?;
    }
    tx.commit().await?;
    customer(pool, me, id).await
}

/// Archives a customer (or brings them back), leaving them out of the
/// lists and pickers. Their orders keep them either way.
pub async fn archive_customer(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    archived: bool,
) -> AppResult<Customer> {
    let n = pool
        .run(
            q("UPDATE customers SET archived_at = CASE WHEN $3 THEN coalesce(archived_at, $4) END \
               WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(archived)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("customer"));
    }
    customer(pool, me, id).await
}

/// Your customers as CSV, for a spreadsheet: archived ones too, each with
/// the address orders ship to, their orders, what they spent and owe.
/// Text goes through [`guard`], so no cell runs as a formula.
pub async fn customers_csv(pool: &Db, me: Uuid) -> AppResult<String> {
    use crate::repo::spool_csv::guard;
    let list = customers(pool, me).await?;
    let mut w = csv::Writer::from_writer(Vec::new());
    let csv_err = |e: csv::Error| AppError::Internal(e.into());
    w.write_record([
        "name",
        "kind",
        "company",
        "email",
        "phone",
        "ships_to",
        "orders",
        "last_ordered_on",
        "spent",
        "owed",
        "tags",
        "notes",
        "added_on",
        "archived_on",
    ])
    .map_err(csv_err)?;
    let opt = |v: &Option<String>| v.as_deref().map(guard).unwrap_or_default();
    // "35 USD; 10 EUR": every currency they bought in.
    let money = |m: &std::collections::BTreeMap<String, Decimal>| {
        m.iter()
            .filter(|(_, v)| !v.is_zero())
            .map(|(c, v)| format!("{} {}", v.normalize(), guard(c)))
            .collect::<Vec<_>>()
            .join("; ")
    };
    for c in &list {
        let ships = c
            .addresses
            .iter()
            .find(|a| a.ships_default)
            .or(c.addresses.first())
            .map(|a| {
                [
                    Some(a.line1.as_str()),
                    a.line2.as_deref(),
                    a.city.as_deref(),
                    a.region.as_deref(),
                    a.postal_code.as_deref(),
                    a.country.as_deref().or(a.country_code.as_deref()),
                ]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .map(guard)
                .collect::<Vec<_>>()
                .join(", ")
            })
            .unwrap_or_default();
        w.write_record([
            guard(&c.name),
            c.kind.as_str().to_string(),
            opt(&c.company),
            opt(&c.email),
            opt(&c.phone),
            ships,
            c.order_count.to_string(),
            c.last_ordered_on.map(|d| d.to_string()).unwrap_or_default(),
            money(&c.spent),
            money(&c.owed),
            c.tags
                .iter()
                .map(|t| guard(t))
                .collect::<Vec<_>>()
                .join("; "),
            opt(&c.notes),
            c.created_at.date_naive().to_string(),
            c.archived_at
                .map(|d| d.date_naive().to_string())
                .unwrap_or_default(),
        ])
        .map_err(csv_err)?;
    }
    String::from_utf8(
        w.into_inner()
            .map_err(|e| AppError::Internal(e.into_error().into()))?,
    )
    .map_err(|e| AppError::Internal(e.into()))
}

/// Everything kept about a customer: them, their orders in full and their
/// history, for a file to give them.
pub async fn customer_data(pool: &Db, me: Uuid, id: Uuid) -> AppResult<CustomerData> {
    let customer = customer(pool, me, id).await?;
    let filter = OrderFilter {
        customer_id: Some(id),
        ..Default::default()
    };
    let mut orders = super::list(pool, me, &filter).await?;
    orders.sort_by_key(|o| (o.created_at, o.number));
    orders.iter_mut().for_each(leave_out_costs);
    let mut history = history::customer_entries(pool, me, id, None).await?;
    history.retain_mut(says_more_than_costs);
    Ok(CustomerData {
        exported_at: Utc::now(),
        customer,
        orders,
        history,
    })
}

/// Takes what an order cost you, and made you, off the copy a customer gets.
fn leave_out_costs(o: &mut Order) {
    o.cost = None;
    o.profit = None;
    o.fees = Decimal::ZERO;
    o.costs.clear();
    o.postage = None;
    o.costs_from_products = false;
    o.labor_minutes = None;
    o.labor_rate = None;
    o.labor_cost = Decimal::ZERO;
    for p in &mut o.payments {
        p.fee = None;
    }
}

/// Takes the same out of a history entry; false when it said nothing else.
fn says_more_than_costs(e: &mut HistoryEntry) -> bool {
    let Some(changes) = e.changes.as_object_mut() else {
        return true;
    };
    let had = changes.len();
    changes.retain(|k, _| {
        !["fee", "costs", "postage", "labor_minutes", "labor_rate"].contains(&k.as_str())
    });
    // A corrected fee also says which payment it was, by its amount.
    changes.len() == had || changes.keys().any(|k| k != "amount")
}

/// What an erased customer is called from then on.
pub const ERASED_NAME: &str = "Erased customer";

/// The keys in a history entry's changes that say who a customer is: their
/// name and contact, the addresses an order copied, an email's recipient
/// and the name of one merged in.
const PERSONAL_KEYS: &[&str] = &[
    "name",
    "tax_id",
    "company",
    "email",
    "phone",
    "recipient",
    "line1",
    "line2",
    "city",
    "region",
    "postal_code",
    "country",
    "billing",
    "to",
    "from",
];

/// Erases a customer. One with orders keeps them, for your totals, as
/// "Erased customer": their contact, notes, tags, addresses and where they
/// came from go, and so do the details their orders copied, the invoice
/// and quote files kept for those orders, and who they were in the
/// history. One with no orders is deleted. Gives the customer, if kept,
/// and the kept files to remove from the uploads folder.
pub async fn erase_customer(
    pool: &Db,
    by: By,
    id: Uuid,
) -> AppResult<(Option<Customer>, Vec<String>)> {
    let me = by.shop;
    let had = customer(pool, me, id).await?;
    if had.order_count == 0 {
        delete_customer(pool, me, id).await?;
        return Ok((None, vec![]));
    }
    let mut tx = pool.begin().await?;
    let mine = "SELECT id FROM orders WHERE owner_id = $1 AND customer_id = $2";
    let files: Vec<(String,)> = tx
        .all(
            q(format!(
                "SELECT file_name FROM order_documents WHERE order_id IN ({mine})"
            ))
            .bind(me)
            .bind(id),
        )
        .await?;
    tx.run(
        q(format!(
            "DELETE FROM order_documents WHERE order_id IN ({mine})"
        ))
        .bind(me)
        .bind(id),
    )
    .await?;
    tx.run(
        q(
            "UPDATE orders SET customer_details = NULL, address_id = NULL, \
             billing_address_id = NULL WHERE owner_id = $1 AND customer_id = $2",
        )
        .bind(me)
        .bind(id),
    )
    .await?;
    for table in ["customer_addresses", "customer_tags", "customer_sources"] {
        tx.run(q(format!("DELETE FROM {table} WHERE customer_id = $1")).bind(id))
            .await?;
    }
    tx.run(q("DELETE FROM customer_not_same WHERE a = $1 OR b = $1").bind(id))
        .await?;
    let at = now();
    tx.run(
        q(
            "UPDATE customers SET name = $2, kind = 'person', company = NULL, email = NULL, \
             phone = NULL, notes = NULL, etsy_buyer_id = NULL, tax_status = 'taxable', \
             exempt_reason = NULL, exempt_region = NULL, exempt_certificate = NULL, \
             exempt_until = NULL, tax_id = NULL, payment_days = NULL, \
             archived_at = coalesce(archived_at, $3), updated_at = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(ERASED_NAME)
        .bind(at),
    )
    .await?;
    // Who they were, out of the history of them and their orders.
    let entries: Vec<(Uuid, String)> = tx
        .all(
            q(format!(
                "SELECT id, changes FROM shop_history WHERE owner_id = $1 \
                 AND ((entity = 'customer' AND entity_id = $2) OR order_id IN ({mine}))"
            ))
            .bind(me)
            .bind(id),
        )
        .await?;
    for (entry, changes) in entries {
        let Ok(serde_json::Value::Object(mut m)) = serde_json::from_str(&changes) else {
            continue;
        };
        let before = m.len();
        m.retain(|k, _| !PERSONAL_KEYS.contains(&k.as_str()));
        if m.len() != before {
            tx.run(
                q("UPDATE shop_history SET changes = $2 WHERE id = $1")
                    .bind(entry)
                    .bind(serde_json::Value::Object(m).to_string()),
            )
            .await?;
        }
    }
    let mut changes = serde_json::Map::new();
    changes.insert("orders".into(), serde_json::json!(had.order_count));
    history::record(&mut tx, by, "customer", id, None, "erased", changes).await?;
    tx.commit().await?;
    let files = files.into_iter().map(|(f,)| f).collect();
    Ok((Some(customer(pool, me, id).await?), files))
}

/// Only a customer with no orders: one with orders is archived instead,
/// so their orders keep them.
pub async fn delete_customer(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let orders: i64 = tx
        .scalar(
            q("SELECT count(*) FROM orders WHERE customer_id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if orders > 0 {
        return Err(AppError::BadRequest(
            "This customer has orders, so they're archived, not deleted.".into(),
        ));
    }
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
    country_code: Option<String>,
    ships_default: Option<bool>,
    bills_default: Option<bool>,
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
            country_code: r.country_code,
            ships_default: r.ships_default.unwrap_or(false),
            bills_default: r.bills_default.unwrap_or(false),
        }
    }
}

/// Where none of a customer's addresses was chosen to ship or bill by
/// default, their oldest is it. `list` is oldest first.
fn settle_defaults(list: &mut [Address]) {
    let mut first: HashMap<Uuid, usize> = HashMap::new();
    let mut ships: HashSet<Uuid> = HashSet::new();
    let mut bills: HashSet<Uuid> = HashSet::new();
    for (i, a) in list.iter().enumerate() {
        first.entry(a.customer_id).or_insert(i);
        if a.ships_default {
            ships.insert(a.customer_id);
        }
        if a.bills_default {
            bills.insert(a.customer_id);
        }
    }
    for (customer, i) in first {
        if !ships.contains(&customer) {
            list[i].ships_default = true;
        }
        if !bills.contains(&customer) {
            list[i].bills_default = true;
        }
    }
}

/// Your customers' addresses, oldest first: all of them, or one
/// customer's, or the ones `orders` ship to and bill. `archived` ones too only when
/// asked, for the orders that ship to them.
pub(super) async fn addresses_of(
    pool: &Db,
    me: Uuid,
    customer: Option<Uuid>,
    orders: &[Uuid],
    archived: bool,
) -> AppResult<Vec<Address>> {
    let these = if orders.is_empty() {
        String::new()
    } else {
        let ids = marks(4, orders.len());
        format!(
            "AND (a.id IN (SELECT address_id FROM orders WHERE id IN ({ids})) \
             OR a.id IN (SELECT billing_address_id FROM orders WHERE id IN ({ids})))"
        )
    };
    let rows: Vec<AddressRow> = pool
        .all(
            orders.iter().fold(
                q(format!(
                    r#"
        SELECT a.id, a.customer_id, a.label, a.recipient, a.line1, a.line2, a.city, a.region,
               a.postal_code, a.country, a.country_code, a.ships_default, a.bills_default
        FROM customer_addresses a
        JOIN customers c ON c.id = a.customer_id
        WHERE c.owner_id = $1
          AND ($2 IS NULL OR a.customer_id = $2)
          AND ($3 OR a.archived_at IS NULL)
          {these}
        ORDER BY a.created_at, a.id
        "#
                ))
                .bind(me)
                .bind(customer)
                .bind(archived),
                |query, id| query.bind(*id),
            ),
        )
        .await?;
    let mut list: Vec<Address> = rows.into_iter().map(Address::from).collect();
    // Some orders' are those addresses alone, not all the customer's.
    if orders.is_empty() {
        settle_defaults(&mut list);
    }
    Ok(list)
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
    /// Some("") clears it; None keeps what it had.
    country_code: Option<String>,
    ships_default: Option<bool>,
    bills_default: Option<bool>,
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
        country_code: match input.country_code.as_deref().map(str::trim) {
            None => None,
            Some("") => Some(String::new()),
            Some(c) if c.len() == 2 && c.chars().all(|x| x.is_ascii_alphabetic()) => {
                Some(c.to_ascii_uppercase())
            }
            Some(_) => {
                return Err(AppError::BadRequest(
                    "a country code has two letters, such as US or GB".into(),
                ));
            }
        },
        ships_default: input.ships_default,
        bills_default: input.bills_default,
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
    let mut tx = pool.begin().await?;
    insert_address(&mut tx, customer_id, a).await?;
    tx.commit().await?;
    customer(pool, me, customer_id).await
}

async fn insert_address(tx: &mut Tx, customer_id: Uuid, a: CleanAddress) -> AppResult<()> {
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO customer_addresses (id, customer_id, label, recipient, line1, line2, city,
                                        region, postal_code, country, created_at, country_code)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        "#)
        .bind(id)
        .bind(customer_id)
        .bind(a.label)
        .bind(a.recipient)
        .bind(a.line1)
        .bind(a.line2)
        .bind(a.city)
        .bind(a.region)
        .bind(a.postal_code)
        .bind(a.country)
        .bind(now())
        .bind(a.country_code.filter(|c| !c.is_empty())),
    )
    .await?;
    mark_defaults(tx, customer_id, id, a.ships_default, a.bills_default).await
}

/// Makes the address the customer's default for shipping or billing, and
/// their others no longer it, or unmarks it; None leaves it as it was.
async fn mark_defaults(
    tx: &mut Tx,
    customer_id: Uuid,
    id: Uuid,
    ships: Option<bool>,
    bills: Option<bool>,
) -> AppResult<()> {
    for (column, wanted) in [("ships_default", ships), ("bills_default", bills)] {
        match wanted {
            Some(true) => {
                tx.run(
                    q(format!(
                        "UPDATE customer_addresses SET {column} = (id = $2) WHERE customer_id = $1"
                    ))
                    .bind(customer_id)
                    .bind(id),
                )
                .await?;
            }
            Some(false) => {
                tx.run(
                    q(format!(
                        "UPDATE customer_addresses SET {column} = FALSE WHERE id = $1"
                    ))
                    .bind(id),
                )
                .await?;
            }
            None => {}
        }
    }
    Ok(())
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
    let mut tx = pool.begin().await?;
    tx.run(
        q(r#"
        UPDATE customer_addresses SET label = $2, recipient = $3, line1 = $4, line2 = $5,
                                      city = $6, region = $7, postal_code = $8, country = $9,
                                      country_code = CASE WHEN $10 IS NULL THEN country_code
                                                          ELSE nullif($10, '') END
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
        .bind(a.country)
        .bind(a.country_code),
    )
    .await?;
    mark_defaults(&mut tx, customer_id, id, a.ships_default, a.bills_default).await?;
    tx.commit().await?;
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
    // One an order ships to or bills is archived, so the order keeps it.
    let used: i64 = tx
        .scalar(
            q("SELECT count(*) FROM orders WHERE address_id = $1 OR billing_address_id = $1")
                .bind(id),
        )
        .await?;
    if used > 0 {
        tx.run(
            q("UPDATE customer_addresses SET archived_at = coalesce(archived_at, $2) WHERE id = $1")
                .bind(id)
                .bind(now()),
        )
        .await?;
    } else {
        tx.run(q("DELETE FROM customer_addresses WHERE id = $1").bind(id))
            .await?;
    }
    tx.commit().await?;
    customer(pool, me, customer_id).await
}
