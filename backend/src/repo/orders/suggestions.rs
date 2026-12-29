//! Finished prints that look made for open orders, offered to count toward
//! them with one press. Nothing is counted by itself.
//!
//! A print is offered when it's finished and not failed, of a model an open
//! order item still needs, finished after that order was made, not counted
//! toward any order yet nor kept as stock, and not marked "not for an order". Its pieces go
//! to the items of a queue entry for its model first, then to the other
//! open items of the model, due first, each up to what it still needs.
//! Prints are shared out oldest first, so two prints don't both offer the
//! same pieces.

use super::{By, history, payments::lock_order, stock};
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    models::{PrintSuggestion, SuggestedPart},
};
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Open {
    id: Uuid,
    order_id: Uuid,
    number: i32,
    customer_name: Option<String>,
    description: String,
    model_id: Uuid,
    quantity: i32,
    plates: i32,
    printed_by_hand: i32,
    ordered_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct Counted {
    item_id: Uuid,
    #[sqlx(try_from = "crate::db::Dec")]
    pieces: Decimal,
}

#[derive(sqlx::FromRow)]
struct Queued {
    order_item_id: Uuid,
    model_id: Uuid,
    pieces_each: i32,
}

#[derive(sqlx::FromRow)]
struct Done {
    id: Uuid,
    name: String,
    model_id: Uuid,
    pieces: Option<i32>,
    finished_at: Option<DateTime<Utc>>,
    at: DateTime<Utc>,
}

/// Every print the shop could count toward its open orders, oldest first.
pub async fn print_suggestions(pool: &Db, shop: Uuid) -> AppResult<Vec<PrintSuggestion>> {
    let open: Vec<Open> = pool
        .all(
            q(r#"
        SELECT i.id, i.order_id, o.number, coalesce(c.company, c.name) AS customer_name,
               i.description, i.model_id, i.quantity, i.plates, i.printed_by_hand,
               o.created_at AS ordered_at
        FROM order_items i
        JOIN orders o ON o.id = i.order_id
        LEFT JOIN customers c ON c.id = o.customer_id
        WHERE o.owner_id = $1 AND o.archived_at IS NULL AND i.model_id IS NOT NULL
          AND o.status IN ('confirmed', 'printing', 'assembling')
        ORDER BY o.due_date IS NULL, o.due_date, o.number, i.sort_order, i.id
        "#)
            .bind(shop),
        )
        .await?;
    if open.is_empty() {
        return Ok(Vec::new());
    }
    let counted: Vec<Counted> = pool
        .all(
            q(r#"
        SELECT x.item_id, sum(x.pieces) AS pieces
        FROM order_item_prints x
        JOIN order_items i ON i.id = x.item_id
        JOIN orders o ON o.id = i.order_id
        WHERE o.owner_id = $1
        GROUP BY x.item_id
        "#)
            .bind(shop),
        )
        .await?;
    let queued: Vec<Queued> = pool
        .all(
            q(r#"
        SELECT l.order_item_id, q.model_id, q.pieces_each
        FROM print_queue_items l
        JOIN print_queue q ON q.id = l.queue_id
        JOIN order_items i ON i.id = l.order_item_id
        JOIN orders o ON o.id = i.order_id
        WHERE o.owner_id = $1
        ORDER BY q.created_at DESC
        "#)
            .bind(shop),
        )
        .await?;
    let done: Vec<Done> = pool
        .all(
            q(r#"
        SELECT p.id, p.name, p.model_id, p.pieces, p.finished_at,
               coalesce(p.finished_at, p.created_at) AS at
        FROM prints p
        WHERE p.owner_id = $1 AND p.model_id IS NOT NULL AND p.outcome <> 'failed'
          AND p.awaiting_print = $2 AND p.printing_on IS NULL AND p.not_for_order = $2
          AND NOT EXISTS (SELECT 1 FROM order_item_prints x WHERE x.print_id = p.id)
          AND NOT EXISTS (SELECT 1 FROM product_stock s WHERE s.print_id = p.id)
        ORDER BY at, p.id
        "#)
            .bind(shop)
            .bind(false),
        )
        .await?;

    let counted: HashMap<Uuid, i64> = counted
        .into_iter()
        .map(|c| (c.item_id, c.pieces.to_i64().unwrap_or(i64::MAX)))
        .collect();
    // What each item still needs, in the units a print counts: pieces, or
    // plates for an item of several plates.
    let mut need: HashMap<Uuid, i64> = open
        .iter()
        .map(|i| {
            let plates = i64::from(i.plates.max(1));
            let wanted = i64::from(i.quantity - i.printed_by_hand).max(0) * plates;
            (
                i.id,
                (wanted - counted.get(&i.id).copied().unwrap_or(0)).max(0),
            )
        })
        .collect();
    let in_queue: HashSet<Uuid> = queued.iter().map(|q| q.order_item_id).collect();
    let mut pieces_each: HashMap<Uuid, i32> = HashMap::new();
    for q in &queued {
        pieces_each.entry(q.model_id).or_insert(q.pieces_each);
    }

    let mut out = Vec::new();
    for p in done {
        let pieces = p
            .pieces
            .or_else(|| pieces_each.get(&p.model_id).copied())
            .unwrap_or(1)
            .max(1);
        let mut left = i64::from(pieces);
        let mut parts = Vec::new();
        // The queue entry's items first, then the rest; each list is due first.
        for queued_first in [true, false] {
            for i in open.iter().filter(|i| {
                i.model_id == p.model_id
                    && i.ordered_at <= p.at
                    && in_queue.contains(&i.id) == queued_first
            }) {
                if left == 0 {
                    break;
                }
                let n = need.get_mut(&i.id).expect("every open item has a need");
                let take = left.min(*n);
                if take == 0 {
                    continue;
                }
                *n -= take;
                left -= take;
                parts.push(SuggestedPart {
                    order_id: i.order_id,
                    number: i.number,
                    customer_name: i.customer_name.clone(),
                    item_id: i.id,
                    description: i.description.clone(),
                    pieces: i32::try_from(take).unwrap_or(i32::MAX),
                    left_over: 0,
                });
            }
        }
        if !parts.is_empty() {
            out.push(PrintSuggestion {
                print_id: p.id,
                print_name: p.name,
                finished_at: p.finished_at,
                model_id: p.model_id,
                pieces,
                parts,
            });
        }
    }
    Ok(out)
}

/// Counts a print toward the orders it's suggested for, all at once. Gives
/// what it counted, for an undo.
pub async fn count_suggested(pool: &Db, by: By, print: Uuid) -> AppResult<PrintSuggestion> {
    let shop = by.shop;
    let mut s = print_suggestions(pool, shop)
        .await?
        .into_iter()
        .find(|s| s.print_id == print)
        .ok_or(AppError::NotFound("print suggestion"))?;
    let mut tx = pool.begin().await?;
    let mut orders: Vec<Uuid> = s.parts.iter().map(|p| p.order_id).collect();
    orders.sort();
    orders.dedup();
    for o in &orders {
        lock_order(&mut tx, shop, *o).await?;
    }
    // Counted meanwhile from somewhere else: offer it again instead.
    let taken: bool = tx
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM order_item_prints WHERE print_id = $1)").bind(print),
        )
        .await?;
    if taken {
        return Err(AppError::Conflict(
            "the print was counted toward an order meanwhile".into(),
        ));
    }
    for part in &s.parts {
        tx.run(
            q("INSERT INTO order_item_prints (item_id, print_id, pieces) VALUES ($1, $2, $3)")
                .bind(part.item_id)
                .bind(print)
                .bind(part.pieces),
        )
        .await?;
        let mut changes = history::change("item", json!(null), json!(part.description));
        changes.insert("item_id".into(), json!(part.item_id));
        changes.insert("print_id".into(), json!([null, print]));
        changes.insert("pieces".into(), json!([null, part.pieces]));
        history::record(
            &mut tx,
            by,
            "order",
            part.order_id,
            Some(part.order_id),
            "print_linked",
            changes,
        )
        .await?;
    }
    // Known only now that they're counted.
    for part in &mut s.parts {
        part.left_over = stock::keepable(&mut tx, part.item_id, print).await?;
    }
    tx.commit().await?;
    Ok(s)
}

/// Says a print is, or after all isn't, not for an order.
pub async fn set_not_for_order(pool: &Db, by: By, print: Uuid, not: bool) -> AppResult<()> {
    let n = pool
        .run(
            q("UPDATE prints SET not_for_order = $3 WHERE id = $1 AND owner_id = $2")
                .bind(print)
                .bind(by.shop)
                .bind(not),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("print"));
    }
    Ok(())
}
