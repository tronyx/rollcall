//! Credits: some of an order taken back on a credit note of its own number
//! (CN-1, CN-2), with its tax worked out from the order's copied rate, or
//! estimated from a typed tax. Its money is paid back as a refund in the
//! same step, so what is owed stays as it was. The order's total stays as
//! invoiced, and its prices, discount, shipping and tax stay with it.

use super::{
    history::{self, By},
    payments::{insert_payment, lock_order, owed, settle},
    *,
};
use crate::models::{Credit, CreditItem, CreditTax, NewCredit, TaxMode};
use crate::tax::{self, Back, Done, Sold};
use serde_json::json;

/// The most credits one order holds.
const MAX_CREDITS: usize = 200;

#[derive(sqlx::FromRow)]
struct Head {
    status: OrderStatus,
    tax_mode: Option<TaxMode>,
    currency: String,
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
    #[sqlx(try_from = "OptDec")]
    tax_included: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct Item {
    id: Uuid,
    quantity: i32,
    #[sqlx(try_from = "Dec")]
    unit_price: Decimal,
    #[sqlx(try_from = "OptDec")]
    discount_share: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    tax_amount: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct Copy {
    prices_include: bool,
    #[sqlx(try_from = "OptDec")]
    shipping_net: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    shipping_tax: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct Part {
    name: String,
    #[sqlx(try_from = "Dec")]
    rate: Decimal,
    #[sqlx(try_from = "Dec")]
    tax_amount: Decimal,
}

#[derive(sqlx::FromRow)]
struct ItemDone {
    item_id: Uuid,
    // A sum: a DECIMAL on MySQL, so read as one everywhere.
    #[sqlx(try_from = "Dec")]
    quantity: Decimal,
    #[sqlx(try_from = "Dec")]
    charged: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
}

#[derive(sqlx::FromRow, Default)]
struct Sums {
    #[sqlx(try_from = "OptDec")]
    money: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    tax: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    shipping: Option<Decimal>,
}

/// What the order's credits took back, in money.
pub(super) async fn credited(tx: &mut Tx, id: Uuid) -> AppResult<Decimal> {
    let s: Sums = sums(tx, id).await?;
    Ok(s.money.unwrap_or_default())
}

async fn sums(tx: &mut Tx, id: Uuid) -> AppResult<Sums> {
    Ok(tx
        .one(
            q(
                "SELECT sum(money) AS money, sum(tax) AS tax, sum(shipping) AS shipping \
             FROM order_credits WHERE order_id = $1",
            )
            .bind(id),
        )
        .await?)
}

/// The order's money as it stands, to see that a change leaves it: its
/// items' numbers and prices, discount, shipping and tax. None when the
/// order has no credit, as then anything goes.
pub(super) async fn held(tx: &mut Tx, id: Uuid) -> AppResult<Option<String>> {
    let n: i64 = tx
        .scalar(q("SELECT count(*) FROM order_credits WHERE order_id = $1").bind(id))
        .await?;
    if n == 0 {
        return Ok(None);
    }
    let h: Head = head(tx, id).await?;
    let items: Vec<Item> = items(tx, id).await?;
    let mut out = format!(
        "{} {} {}",
        h.discount.normalize(),
        h.shipping.normalize(),
        h.tax.normalize()
    );
    for i in items {
        out.push_str(&format!(
            " {}:{}:{}",
            i.id,
            i.quantity,
            i.unit_price.normalize()
        ));
    }
    Ok(Some(out))
}

/// Refuses a change to a credited order's money.
pub(super) async fn still_held(tx: &mut Tx, id: Uuid, was: Option<String>) -> AppResult<()> {
    let Some(was) = was else {
        return Ok(());
    };
    if held(tx, id).await?.as_deref() != Some(was.as_str()) {
        return Err(AppError::BadRequest(
            "This order has a credit note, so its items, prices, discount, shipping and tax \
             stay as invoiced. Take more back with another credit."
                .into(),
        ));
    }
    Ok(())
}

async fn head(tx: &mut Tx, id: Uuid) -> AppResult<Head> {
    Ok(tx
        .one(
            q(
                "SELECT status, tax_mode, currency, discount, shipping, tax, tax_included \
             FROM orders WHERE id = $1",
            )
            .bind(id),
        )
        .await?)
}

async fn items(tx: &mut Tx, id: Uuid) -> AppResult<Vec<Item>> {
    Ok(tx
        .all(
            q(
                "SELECT id, quantity, unit_price, discount_share, tax_amount FROM order_items \
             WHERE order_id = $1 ORDER BY sort_order, id",
            )
            .bind(id),
        )
        .await?)
}

fn refuse<T>(why: &str) -> AppResult<T> {
    Err(AppError::BadRequest(why.into()))
}

/// Takes some of an order back on a credit note, and pays its money back
/// as a refund unless told not to.
pub async fn add_credit(pool: &Db, by: By, id: Uuid, input: &NewCredit) -> AppResult<Order> {
    let me = by.shop;
    let kinds = [
        !input.items.is_empty() || input.shipping,
        input.amount.is_some(),
        input.tax_only.is_some(),
    ];
    match kinds.iter().filter(|k| **k).count() {
        0 => return refuse("Say what comes back: items, the shipping, an amount or tax."),
        1 => {}
        _ => {
            return refuse(
                "A credit is items and shipping, an amount, or tax alone: one at a time.",
            );
        }
    }
    let reason = text(input.reason.as_deref(), "the reason", 500)?;
    let note = text(input.note.as_deref(), "a note", 500)?;
    let method = text(input.method.as_deref(), "the refund's method", 100)?;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let h = head(&mut tx, id).await?;
    if matches!(h.status, OrderStatus::Quote) {
        return refuse("A quote has nothing to credit.");
    }
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM order_credits WHERE order_id = $1").bind(id))
        .await?;
    if count as usize >= MAX_CREDITS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_CREDITS} credits"
        )));
    }
    let places = tax::places(&h.currency);
    let worked = h.tax_mode == Some(TaxMode::Rate);
    let copy: Option<Copy> = tx
        .opt(
            q("SELECT prices_include, shipping_net, shipping_tax FROM order_tax WHERE order_id = $1")
                .bind(id),
        )
        .await?;
    let include = worked && copy.as_ref().is_some_and(|c| c.prices_include);
    let parts: Vec<Part> = if worked {
        tx.all(
            q(
                "SELECT name, rate, tax_amount FROM order_taxes WHERE order_id = $1 \
               ORDER BY sort_order, id",
            )
            .bind(id),
        )
        .await?
    } else {
        vec![]
    };
    let all_items = items(&mut tx, id).await?;
    let subtotal: Decimal = all_items
        .iter()
        .map(|i| i.unit_price * Decimal::from(i.quantity))
        .sum();
    let order_tax = h.tax + h.tax_included.unwrap_or_default();
    let total = subtotal - h.discount + h.shipping + h.tax;
    let before_tax = total - order_tax;
    let done = sums(&mut tx, id).await?;
    let left = total - done.money.unwrap_or_default();
    let left_tax = order_tax - done.tax.unwrap_or_default();
    // A typed tax's share of what was charged before tax.
    let guess = |charged: Decimal| {
        if before_tax <= Decimal::ZERO {
            Decimal::ZERO
        } else {
            tax::half_up(charged * order_tax / before_tax, places)
        }
    };

    let mut back = Back::default();
    let mut ship = (Decimal::ZERO, Decimal::ZERO);
    let mut lines: Vec<(Uuid, i32, Back)> = vec![];
    let mut estimated = !worked && order_tax > Decimal::ZERO;
    if kinds[0] {
        let item_discounts = if worked {
            None
        } else {
            let gross: Vec<Decimal> = all_items
                .iter()
                .map(|i| i.unit_price * Decimal::from(i.quantity))
                .collect();
            Some(tax::share(h.discount.min(subtotal), &gross, places))
        };
        let before: Vec<ItemDone> = tx
            .all(
                q(
                    "SELECT ci.item_id, sum(ci.quantity) AS quantity, sum(ci.charged) AS charged, \
                     sum(ci.tax) AS tax FROM order_credit_items ci \
                     JOIN order_credits c ON c.id = ci.credit_id \
                     WHERE c.order_id = $1 GROUP BY ci.item_id",
                )
                .bind(id),
            )
            .await?;
        let mut seen = HashSet::new();
        for want in &input.items {
            if !seen.insert(want.item_id) {
                return refuse("Name each item once.");
            }
            let Some((at, item)) = all_items
                .iter()
                .enumerate()
                .find(|(_, i)| i.id == want.item_id)
            else {
                return Err(AppError::NotFound("item"));
            };
            let gross = item.unit_price * Decimal::from(item.quantity);
            let charged = match &item_discounts {
                Some(d) => gross - d[at],
                None => gross - item.discount_share.unwrap_or_default(),
            };
            let sold = Sold {
                quantity: Decimal::from(item.quantity),
                charged,
                tax: if worked {
                    item.tax_amount.unwrap_or_default()
                } else {
                    guess(charged)
                },
            };
            let was = before
                .iter()
                .find(|b| b.item_id == item.id)
                .map(|b| Done {
                    quantity: b.quantity,
                    charged: b.charged,
                    tax: b.tax,
                })
                .unwrap_or_default();
            let b = tax::item_back(&sold, &was, Decimal::from(want.quantity), include, places)?;
            back.charged += b.charged;
            back.tax += b.tax;
            back.money += b.money;
            lines.push((item.id, want.quantity, b));
        }
        if input.shipping {
            if done.shipping.unwrap_or_default() > Decimal::ZERO {
                return refuse("The shipping has already come back.");
            }
            let net = (h.shipping - (h.discount - subtotal).max(Decimal::ZERO)).max(Decimal::ZERO);
            let (net, st) = match copy.as_ref().filter(|_| worked) {
                Some(c) => (
                    c.shipping_net.unwrap_or(net),
                    c.shipping_tax.unwrap_or_default(),
                ),
                None => (net, guess(net)),
            };
            if net <= Decimal::ZERO {
                return refuse("This order has no shipping to take back.");
            }
            ship = (net, st);
            back.charged += net;
            back.tax += st;
            back.money += if include { net } else { net + st };
        }
    } else if let Some(amount) = input.amount {
        let amount = money(amount, "the amount")?;
        if let Some(t) = input.tax {
            if worked {
                return refuse("The tax comes from the order's rate.");
            }
            let t = money(t, "the tax")?;
            if t > amount {
                return refuse("The tax is at most the amount.");
            }
            tax::amount_back(amount, left, left_tax, false, places)?;
            if t > left_tax {
                return Err(AppError::BadRequest(format!(
                    "At most {left_tax} of tax is left to refund."
                )));
            }
            back = Back {
                charged: amount - t,
                tax: t,
                money: amount,
            };
            estimated = false;
        } else {
            back = tax::amount_back(amount, left, left_tax, include, places)?;
        }
    } else if let Some(t) = input.tax_only {
        back = tax::tax_back(money(t, "the tax")?, left_tax)?;
        estimated = false;
    }
    if back.money <= Decimal::ZERO {
        return refuse("Nothing is left to take back.");
    }
    if back.money > left {
        return Err(AppError::BadRequest(format!(
            "At most {left} is left to refund."
        )));
    }
    if back.tax > left_tax {
        return Err(AppError::BadRequest(format!(
            "At most {left_tax} of tax is left to refund."
        )));
    }
    if back.tax == Decimal::ZERO {
        estimated = false;
    }

    // Its tax over the parts, by what is left of each.
    let mut part_taxes = vec![];
    if !parts.is_empty() && back.tax > Decimal::ZERO {
        #[derive(sqlx::FromRow)]
        struct PartDone {
            sort_order: i32,
            #[sqlx(try_from = "Dec")]
            tax_amount: Decimal,
        }
        let was: Vec<PartDone> = tx
            .all(
                q("SELECT t.sort_order, sum(t.tax_amount) AS tax_amount \
                     FROM order_credit_taxes t JOIN order_credits c ON c.id = t.credit_id \
                     WHERE c.order_id = $1 GROUP BY t.sort_order")
                .bind(id),
            )
            .await?;
        let rest: Vec<Decimal> = parts
            .iter()
            .enumerate()
            .map(|(n, p)| {
                let gone = was
                    .iter()
                    .find(|w| w.sort_order as usize == n)
                    .map(|w| w.tax_amount)
                    .unwrap_or_default();
                (p.tax_amount - gone).max(Decimal::ZERO)
            })
            .collect();
        part_taxes = tax::parts_back(back.tax, &rest, places);
    }

    let at = now();
    let credited_on = input.credited_on.unwrap_or_else(|| at.date_naive());
    let refund_id = if input.refund {
        let (_, paid) = owed(&mut tx, id).await?;
        if back.money > paid {
            return Err(AppError::BadRequest(format!(
                "A refund is at most what was paid: {paid}. Send \"refund\": false to only \
                 lower what is owed."
            )));
        }
        let note = Some(format!(
            "Credit note CN-{}",
            next_number(&mut tx, me, false).await?
        ));
        Some(
            insert_payment(
                &mut tx,
                by,
                id,
                PaymentKind::Refund,
                back.money,
                method,
                credited_on,
                note,
            )
            .await?,
        )
    } else {
        None
    };
    let number = next_number(&mut tx, me, true).await?;
    let credit = new_id();
    tx.run(
        q(
            "INSERT INTO order_credits (id, owner_id, order_id, number, credited_on, charged, \
             tax, money, shipping, shipping_tax, tax_estimated, reason, note, refund_id, \
             created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, \
             $15)",
        )
        .bind(credit)
        .bind(me)
        .bind(id)
        .bind(number)
        .bind(credited_on)
        .bind(back.charged)
        .bind(back.tax)
        .bind(back.money)
        .bind(ship.0)
        .bind(ship.1)
        .bind(estimated)
        .bind(reason.clone())
        .bind(note.clone())
        .bind(refund_id)
        .bind(at),
    )
    .await?;
    for (item, quantity, b) in &lines {
        tx.run(
            q(
                "INSERT INTO order_credit_items (credit_id, item_id, quantity, charged, tax) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(credit)
            .bind(*item)
            .bind(*quantity)
            .bind(b.charged)
            .bind(b.tax),
        )
        .await?;
    }
    for (n, (p, amount)) in parts.iter().zip(&part_taxes).enumerate() {
        tx.run(
            q(
                "INSERT INTO order_credit_taxes (id, credit_id, name, rate, tax_amount, \
                 sort_order) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(new_id())
            .bind(credit)
            .bind(p.name.clone())
            .bind(p.rate)
            .bind(*amount)
            .bind(n as i32),
        )
        .await?;
    }
    let changes = history::diff(
        &json!({}),
        &json!({
            "number": format!("CN-{number}"),
            "credited_on": credited_on,
            "money": history::num(back.money),
            "tax": history::num(back.tax),
            "reason": reason,
        }),
    );
    history::record(&mut tx, by, "credit", credit, Some(id), "created", changes).await?;
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

/// The shop's next credit note number, taken when `take`, else only seen.
async fn next_number(tx: &mut Tx, me: Uuid, take: bool) -> AppResult<i32> {
    let highest: i32 = tx
        .scalar(
            q("SELECT coalesce(max(number), 0) FROM order_credits WHERE owner_id = $1").bind(me),
        )
        .await?;
    let counted: Option<Option<i32>> = tx
        .scalar_opt(q("SELECT last_credit FROM order_numbers WHERE owner_id = $1").bind(me))
        .await?;
    let n = highest.max(counted.flatten().unwrap_or(0)) + 1;
    if !take {
        return Ok(n);
    }
    if counted.is_some() {
        tx.run(
            q("UPDATE order_numbers SET last_credit = $2 WHERE owner_id = $1")
                .bind(me)
                .bind(n),
        )
        .await?;
    } else {
        tx.run(
            q(
                "INSERT INTO order_numbers (owner_id, last_number, last_credit) \
                 VALUES ($1, 0, $2)",
            )
            .bind(me)
            .bind(n),
        )
        .await?;
    }
    Ok(n)
}

/// A shop's credits (or one order's), oldest first, by order.
pub(super) async fn of_orders(
    pool: &Db,
    me: Uuid,
    only: Option<Uuid>,
) -> AppResult<HashMap<Uuid, Vec<Credit>>> {
    let mut out: HashMap<Uuid, Vec<Credit>> = HashMap::new();
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        order_id: Uuid,
        number: i32,
        credited_on: NaiveDate,
        #[sqlx(try_from = "Dec")]
        charged: Decimal,
        #[sqlx(try_from = "Dec")]
        tax: Decimal,
        #[sqlx(try_from = "Dec")]
        money: Decimal,
        #[sqlx(try_from = "Dec")]
        shipping: Decimal,
        #[sqlx(try_from = "Dec")]
        shipping_tax: Decimal,
        tax_estimated: bool,
        reason: Option<String>,
        note: Option<String>,
        refund_id: Option<Uuid>,
        created_at: DateTime<Utc>,
    }
    #[derive(sqlx::FromRow)]
    struct ItemRow {
        credit_id: Uuid,
        item_id: Uuid,
        quantity: i32,
        #[sqlx(try_from = "Dec")]
        charged: Decimal,
        #[sqlx(try_from = "Dec")]
        tax: Decimal,
    }
    #[derive(sqlx::FromRow)]
    struct TaxRow {
        credit_id: Uuid,
        name: String,
        #[sqlx(try_from = "Dec")]
        rate: Decimal,
        #[sqlx(try_from = "Dec")]
        tax_amount: Decimal,
    }
    let mut by_credit_items: HashMap<Uuid, Vec<CreditItem>> = HashMap::new();
    let mut by_credit_taxes: HashMap<Uuid, Vec<CreditTax>> = HashMap::new();
    let rows: Vec<Row> = pool
        .all(
            q(
                "SELECT c.id, c.order_id, c.number, c.credited_on, c.charged, c.tax, c.money, \
               c.shipping, c.shipping_tax, c.tax_estimated, c.reason, c.note, c.refund_id, \
               c.created_at FROM order_credits c JOIN orders o ON o.id = c.order_id \
               WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2) ORDER BY c.number",
            )
            .bind(me)
            .bind(only),
        )
        .await?;
    if rows.is_empty() {
        return Ok(out);
    }
    let items: Vec<ItemRow> = pool
        .all(
            q(
                "SELECT ci.credit_id, ci.item_id, ci.quantity, ci.charged, ci.tax \
               FROM order_credit_items ci JOIN order_credits c ON c.id = ci.credit_id \
               JOIN orders o ON o.id = c.order_id \
               WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2)",
            )
            .bind(me)
            .bind(only),
        )
        .await?;
    for r in items {
        by_credit_items
            .entry(r.credit_id)
            .or_default()
            .push(CreditItem {
                item_id: r.item_id,
                quantity: r.quantity,
                charged: r.charged,
                tax: r.tax,
            });
    }
    let taxes: Vec<TaxRow> = pool
        .all(
            q("SELECT t.credit_id, t.name, t.rate, t.tax_amount \
               FROM order_credit_taxes t JOIN order_credits c ON c.id = t.credit_id \
               JOIN orders o ON o.id = c.order_id \
               WHERE o.owner_id = $1 AND ($2 IS NULL OR o.id = $2) \
               ORDER BY t.credit_id, t.sort_order")
            .bind(me)
            .bind(only),
        )
        .await?;
    for r in taxes {
        by_credit_taxes
            .entry(r.credit_id)
            .or_default()
            .push(CreditTax {
                name: r.name,
                rate: r.rate,
                tax_amount: r.tax_amount,
            });
    }
    for r in rows {
        out.entry(r.order_id).or_default().push(Credit {
            items: by_credit_items.remove(&r.id).unwrap_or_default(),
            taxes: by_credit_taxes.remove(&r.id).unwrap_or_default(),
            id: r.id,
            number: r.number,
            credited_on: r.credited_on,
            charged: r.charged,
            tax: r.tax,
            money: r.money,
            shipping: r.shipping,
            shipping_tax: r.shipping_tax,
            tax_estimated: r.tax_estimated,
            reason: r.reason,
            note: r.note,
            refund_id: r.refund_id,
            created_at: r.created_at,
        });
    }
    Ok(out)
}
