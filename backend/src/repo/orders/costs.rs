//! What an order costs besides its prints and its payments' fees: postage,
//! packaging and the like, and the time it took.

use super::{
    history::{self, By},
    payments::lock_order,
    write::default_currency,
    *,
};
use crate::models::{OrderCost, SetOrderCosts, ShopCosts};
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

/// The most costs one order holds.
const MAX_COSTS: usize = 20;
/// The most minutes an order takes: a year and a bit of working days.
const MAX_MINUTES: i32 = 200_000;

/// An amount rounded to cents, half away from zero, as money is.
pub(crate) fn cents(v: Decimal) -> Decimal {
    v.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// What so many minutes come to at a rate per hour.
pub(super) fn labor(minutes: Option<i32>, rate: Option<Decimal>) -> Decimal {
    match (minutes, rate) {
        (Some(m), Some(r)) => cents(Decimal::from(m) * r / Decimal::from(60)),
        _ => Decimal::ZERO,
    }
}

#[derive(sqlx::FromRow)]
struct CostRow {
    order_id: Uuid,
    #[sqlx(flatten)]
    cost: OrderCost,
}

/// The costs of your orders: of the ones in `only`, or all of them.
pub(super) async fn of_orders(
    pool: &Db,
    me: Uuid,
    only: &[Uuid],
) -> AppResult<HashMap<Uuid, Vec<OrderCost>>> {
    let rows: Vec<CostRow> = pool
        .all(orders_query(
            "SELECT c.order_id, c.label, c.amount FROM order_costs c \
             JOIN orders o ON o.id = c.order_id WHERE o.owner_id = $1 AND {ORDERS} \
             ORDER BY c.sort_order, c.id",
            me,
            only,
        ))
        .await?;
    let mut out: HashMap<Uuid, Vec<OrderCost>> = HashMap::new();
    for r in rows {
        out.entry(r.order_id).or_default().push(r.cost);
    }
    Ok(out)
}

pub async fn shop_costs(pool: &Db, me: Uuid) -> AppResult<ShopCosts> {
    let rate: Option<Option<Dec>> = pool
        .scalar_opt(q("SELECT labor_per_hour FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(ShopCosts {
        labor_per_hour: rate.flatten().map(|r| r.0),
    })
}

pub async fn set_shop_costs(pool: &Db, me: Uuid, input: &ShopCosts) -> AppResult<ShopCosts> {
    let rate = input
        .labor_per_hour
        .map(|r| money(r, "an hour of your time"))
        .transpose()?;
    pool.run(
        q("UPDATE user_settings SET labor_per_hour = $2, updated_at = $3 WHERE user_id = $1")
            .bind(me)
            .bind(rate)
            .bind(now()),
    )
    .await?;
    shop_costs(pool, me).await
}

#[derive(sqlx::FromRow)]
struct Was {
    currency: String,
    #[sqlx(try_from = "OptDec")]
    postage: Option<Decimal>,
    labor_minutes: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    labor_rate: Option<Decimal>,
}

/// The costs as the history compares them.
fn fields(
    costs: &[OrderCost],
    postage: Option<Decimal>,
    minutes: Option<i32>,
    rate: Option<Decimal>,
) -> Value {
    json!({
        "costs": costs
            .iter()
            .map(|c| json!({ "label": c.label, "amount": history::num(c.amount) }))
            .collect::<Vec<_>>(),
        "postage": postage.map(history::num),
        "labor_minutes": minutes,
        "labor_rate": rate.map(history::num),
    })
}

/// Sets all of an order's own costs, in place of the ones it had.
pub async fn set_costs(pool: &Db, by: By, id: Uuid, input: &SetOrderCosts) -> AppResult<Order> {
    let me = by.shop;
    if input.costs.len() > MAX_COSTS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_COSTS} costs"
        )));
    }
    let mut costs = Vec::with_capacity(input.costs.len());
    for c in &input.costs {
        costs.push(OrderCost {
            label: text(Some(&c.label), "a cost's name", 100)?
                .ok_or_else(|| AppError::BadRequest("say what each cost was for".into()))?,
            amount: money(c.amount, "a cost")?,
        });
    }
    if input
        .labor_minutes
        .is_some_and(|m| !(0..=MAX_MINUTES).contains(&m))
    {
        return Err(AppError::BadRequest(format!(
            "the time an order took is 0 to {MAX_MINUTES} minutes"
        )));
    }
    let postage = input.postage.map(|p| money(p, "postage")).transpose()?;
    let given = input
        .labor_rate
        .map(|r| money(r, "an hour of your time"))
        .transpose()?;

    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let was: Was = tx
        .one(
            q("SELECT currency, postage, labor_minutes, labor_rate FROM orders WHERE id = $1")
                .bind(id),
        )
        .await?;
    let had: Vec<OrderCost> = tx
        .all(
            q("SELECT label, amount FROM order_costs WHERE order_id = $1 ORDER BY sort_order, id")
                .bind(id),
        )
        .await?;
    let rate = own_rate(
        &mut tx,
        me,
        &was.currency,
        input.labor_minutes,
        given.or(was.labor_rate),
    )
    .await?;
    let changes = history::diff(
        &fields(&had, was.postage, was.labor_minutes, was.labor_rate),
        &fields(&costs, postage, input.labor_minutes, rate),
    );
    if !changes.is_empty() {
        store(&mut tx, id, &costs, postage, input.labor_minutes, rate).await?;
        // Postage isn't a product's: what is stays theirs until it's changed.
        if changes.keys().any(|k| k != "postage") {
            tx.run(
                q("UPDATE orders SET costs_from_products = $2 WHERE id = $1")
                    .bind(id)
                    .bind(false),
            )
            .await?;
        }
        history::record(&mut tx, by, "order", id, Some(id), "changed", changes).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Keeps what an order's label cost as its postage, unless it has one.
/// The order is locked already.
pub(super) async fn postage_paid(tx: &mut Tx, by: By, id: Uuid, postage: Decimal) -> AppResult<()> {
    let has: Option<Dec> = tx
        .scalar(q("SELECT postage FROM orders WHERE id = $1").bind(id))
        .await?;
    if has.is_some() {
        return Ok(());
    }
    tx.run(
        q("UPDATE orders SET postage = $2 WHERE id = $1")
            .bind(id)
            .bind(postage),
    )
    .await?;
    let changes = history::change("postage", Value::Null, history::num(postage));
    history::record(tx, by, "order", id, Some(id), "changed", changes).await
}

/// What an hour counts for on an order whose time is so many minutes: the
/// rate it has, else your usual one, which later changes to it don't follow.
/// In another currency than yours, that one means nothing.
async fn own_rate(
    tx: &mut Tx,
    me: Uuid,
    currency: &str,
    minutes: Option<i32>,
    has: Option<Decimal>,
) -> AppResult<Option<Decimal>> {
    if minutes.is_none() || has.is_some() {
        return Ok(has.filter(|_| minutes.is_some()));
    }
    if currency.trim() != default_currency(tx, me).await? {
        return Ok(None);
    }
    let usual: Option<Option<Dec>> = tx
        .scalar_opt(q("SELECT labor_per_hour FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(usual.flatten().map(|r| r.0))
}

/// Writes an order's costs in place of the ones it had.
async fn store(
    tx: &mut Tx,
    id: Uuid,
    costs: &[OrderCost],
    postage: Option<Decimal>,
    minutes: Option<i32>,
    rate: Option<Decimal>,
) -> AppResult<()> {
    tx.run(
        q("UPDATE orders SET labor_minutes = $2, labor_rate = $3, postage = $4 WHERE id = $1")
            .bind(id)
            .bind(minutes)
            .bind(rate)
            .bind(postage),
    )
    .await?;
    tx.run(q("DELETE FROM order_costs WHERE order_id = $1").bind(id))
        .await?;
    for (i, c) in costs.iter().enumerate() {
        tx.run(
            q(
                "INSERT INTO order_costs (id, order_id, sort_order, label, amount) \
               VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(new_id())
            .bind(id)
            .bind(i as i32)
            .bind(c.label.clone())
            .bind(c.amount),
        )
        .await?;
    }
    Ok(())
}

/// What an order sells of the shop's products, which its costs follow: its
/// currency, and how many of each option.
pub(super) type Sold = (String, BTreeMap<Uuid, i64>);

pub(super) async fn sold(tx: &mut Tx, id: Uuid) -> AppResult<Sold> {
    let currency: String = tx
        .scalar(q("SELECT currency FROM orders WHERE id = $1").bind(id))
        .await?;
    let rows: Vec<(Uuid, i32)> = tx
        .all(
            q("SELECT product_option_id, quantity FROM order_items \
               WHERE order_id = $1 AND product_option_id IS NOT NULL")
            .bind(id),
        )
        .await?;
    let mut of = BTreeMap::new();
    for (option, n) in rows {
        *of.entry(option).or_default() += i64::from(n);
    }
    Ok((currency.trim().to_string(), of))
}

/// Works out an order's packaging and time from the products it sells, when
/// it's new or they changed since `before`, unless they were set by hand.
/// Gives what changed, for its history.
pub(super) async fn from_products(
    tx: &mut Tx,
    me: Uuid,
    id: Uuid,
    before: Option<Sold>,
) -> AppResult<Map<String, Value>> {
    let now = sold(tx, id).await?;
    if before.is_none() {
        tx.run(
            q("UPDATE orders SET costs_from_products = $2 WHERE id = $1")
                .bind(id)
                .bind(true),
        )
        .await?;
    }
    let follows: Option<bool> = tx
        .scalar(q("SELECT costs_from_products FROM orders WHERE id = $1").bind(id))
        .await?;
    if follows != Some(true) || before.as_ref() == Some(&now) {
        return Ok(Map::new());
    }
    #[derive(sqlx::FromRow)]
    struct Each {
        id: Uuid,
        currency: String,
        #[sqlx(try_from = "OptDec")]
        packaging: Option<Decimal>,
        #[sqlx(try_from = "OptDec")]
        labor_minutes: Option<Decimal>,
    }
    let (currency, counts) = now;
    let mut packaging = Decimal::ZERO;
    let mut minutes: Option<Decimal> = None;
    if !counts.is_empty() {
        let query = q(format!(
            "SELECT o.id, p.currency, p.packaging, p.labor_minutes FROM product_options o \
             JOIN products p ON p.id = o.product_id WHERE o.id IN ({})",
            marks(1, counts.len())
        ));
        let each: Vec<Each> = tx
            .all(counts.keys().fold(query, |query, o| query.bind(*o)))
            .await?;
        for e in each {
            let n = Decimal::from(counts[&e.id]);
            if e.currency.trim() == currency {
                packaging += n * e.packaging.unwrap_or_default();
            }
            if let Some(m) = e.labor_minutes {
                *minutes.get_or_insert_default() += n * m;
            }
        }
    }
    let costs: Vec<OrderCost> = (packaging > Decimal::ZERO)
        .then(|| OrderCost {
            label: "Packaging".into(),
            amount: cents(packaging).min(MAX_MONEY),
        })
        .into_iter()
        .collect();
    // Whole minutes, any part of one counted.
    let minutes = minutes.map(|m| m.ceil().to_i32().unwrap_or(MAX_MINUTES).min(MAX_MINUTES));

    let was: Was = tx
        .one(
            q("SELECT currency, postage, labor_minutes, labor_rate FROM orders WHERE id = $1")
                .bind(id),
        )
        .await?;
    let had: Vec<OrderCost> = tx
        .all(
            q("SELECT label, amount FROM order_costs WHERE order_id = $1 ORDER BY sort_order, id")
                .bind(id),
        )
        .await?;
    let rate = own_rate(tx, me, &was.currency, minutes, was.labor_rate).await?;
    let changes = history::diff(
        &fields(&had, was.postage, was.labor_minutes, was.labor_rate),
        &fields(&costs, was.postage, minutes, rate),
    );
    if !changes.is_empty() {
        store(tx, id, &costs, was.postage, minutes, rate).await?;
    }
    Ok(changes)
}
