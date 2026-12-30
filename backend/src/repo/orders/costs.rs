//! What an order costs besides its prints and its payments' fees: postage,
//! packaging and the like, and the time it took.

use super::{
    history::{self, By},
    payments::lock_order,
    write::default_currency,
    *,
};
use crate::models::{OrderCost, SetOrderCosts, ShopCosts};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The most costs one order holds.
const MAX_COSTS: usize = 20;
/// The most minutes an order takes: a year and a bit of working days.
const MAX_MINUTES: i32 = 200_000;

/// An amount rounded to cents, half away from zero, as money is.
pub(super) fn cents(v: Decimal) -> Decimal {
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
    // The rate is the order's own copy: your usual one changing later
    // changes no order. In another currency that one means nothing.
    let rate = match (input.labor_minutes, given.or(was.labor_rate)) {
        (None, _) => None,
        (Some(_), Some(rate)) => Some(rate),
        (Some(_), None) if was.currency.trim() == default_currency(&mut tx, me).await? => {
            let usual: Option<Option<Dec>> = tx
                .scalar_opt(
                    q("SELECT labor_per_hour FROM user_settings WHERE user_id = $1").bind(me),
                )
                .await?;
            usual.flatten().map(|r| r.0)
        }
        (Some(_), None) => None,
    };
    let changes = history::diff(
        &fields(&had, was.postage, was.labor_minutes, was.labor_rate),
        &fields(&costs, postage, input.labor_minutes, rate),
    );
    if !changes.is_empty() {
        tx.run(
            q("UPDATE orders SET labor_minutes = $2, labor_rate = $3, postage = $4 WHERE id = $1")
                .bind(id)
                .bind(input.labor_minutes)
                .bind(rate)
                .bind(postage),
        )
        .await?;
        tx.run(q("DELETE FROM order_costs WHERE order_id = $1").bind(id))
            .await?;
        for (i, c) in costs.into_iter().enumerate() {
            tx.run(
                q(
                    "INSERT INTO order_costs (id, order_id, sort_order, label, amount) \
                   VALUES ($1, $2, $3, $4, $5)",
                )
                .bind(new_id())
                .bind(id)
                .bind(i as i32)
                .bind(c.label)
                .bind(c.amount),
            )
            .await?;
        }
        history::record(&mut tx, by, "order", id, Some(id), "changed", changes).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}
