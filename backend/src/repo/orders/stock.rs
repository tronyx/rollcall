//! Pieces made and not sold yet: what's left over of a print, kept as stock
//! of a product's option, or a count set by hand. An item that takes some
//! gets their print counted toward it, so it pays their share of it.

use super::payments::{lock_account, lock_order};
use super::write::{item_named, item_of};
use super::*;
use crate::models::{Order, OrderStatus, Product};
use serde_json::json;

/// How many of `made` pieces are in no order and not in stock.
pub(super) fn left_over(made: i32, linked: i64, stocked: i64) -> i32 {
    i32::try_from((i64::from(made) - linked - stocked).max(0)).unwrap_or(i32::MAX)
}

#[derive(sqlx::FromRow)]
struct Lot {
    id: Uuid,
    print_id: Option<Uuid>,
    pieces: i32,
}

/// An option's stock, the oldest first.
async fn lots(tx: &mut Tx, option: Uuid) -> AppResult<Vec<Lot>> {
    Ok(tx
        .all(
            q("SELECT id, print_id, pieces FROM product_stock \
               WHERE option_id = $1 AND pieces > 0 ORDER BY created_at, id")
            .bind(option),
        )
        .await?)
}

/// Adds pieces to an option's stock, beside the ones it has of the print.
async fn put(tx: &mut Tx, option: Uuid, print: Option<Uuid>, pieces: i32) -> AppResult<()> {
    let has: Option<Uuid> = match print {
        Some(p) => {
            tx.scalar_opt(
                q("SELECT id FROM product_stock WHERE option_id = $1 AND print_id = $2")
                    .bind(option)
                    .bind(p),
            )
            .await?
        }
        None => {
            tx.scalar_opt(
                q(
                    "SELECT id FROM product_stock WHERE option_id = $1 AND print_id IS NULL \
                   ORDER BY created_at, id LIMIT 1",
                )
                .bind(option),
            )
            .await?
        }
    };
    match has {
        Some(id) => {
            tx.run(
                q("UPDATE product_stock SET pieces = pieces + $2 WHERE id = $1")
                    .bind(id)
                    .bind(pieces),
            )
            .await?;
        }
        None => {
            tx.run(
                q(
                    "INSERT INTO product_stock (id, option_id, print_id, pieces, created_at) \
                   VALUES ($1, $2, $3, $4, $5)",
                )
                .bind(new_id())
                .bind(option)
                .bind(print)
                .bind(pieces)
                .bind(now()),
            )
            .await?;
        }
    }
    Ok(())
}

/// What's left over of a finished print counted toward an item, to keep as
/// stock of the item's product: the option, the pieces and how many the
/// print made in all.
async fn leftover_of(tx: &mut Tx, item: Uuid, print: Uuid) -> AppResult<Option<(Uuid, i32, i32)>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        option_id: Uuid,
        plates: i32,
        per_plate: i32,
        pieces: Option<i32>,
    }
    let Some(r): Option<Row> = tx
        .opt(
            q(
                "SELECT o.id AS option_id, i.plates, pr.pieces_per_plate AS per_plate, p.pieces \
               FROM order_item_prints l JOIN order_items i ON i.id = l.item_id \
               JOIN product_options o ON o.id = i.product_option_id \
               JOIN products pr ON pr.id = o.product_id \
               JOIN prints p ON p.id = l.print_id \
               WHERE l.item_id = $1 AND l.print_id = $2 AND p.outcome <> 'failed' \
                 AND p.awaiting_print = $3",
            )
            .bind(item)
            .bind(print)
            .bind(false),
        )
        .await?
    else {
        return Ok(None);
    };
    // With several plates to a piece, a print makes plates, not pieces.
    if r.plates > 1 {
        return Ok(None);
    }
    let linked: Vec<i32> = tx
        .column(q("SELECT pieces FROM order_item_prints WHERE print_id = $1").bind(print))
        .await?;
    let stocked: Vec<(i32, i32)> = tx
        .all(q("SELECT pieces, discarded FROM product_stock WHERE print_id = $1").bind(print))
        .await?;
    let made = r.pieces.unwrap_or(r.per_plate);
    let left = left_over(
        made,
        linked.iter().map(|n| i64::from(*n)).sum(),
        stocked
            .iter()
            .map(|(n, d)| i64::from(*n) + i64::from(*d))
            .sum(),
    );
    Ok((left > 0).then_some((r.option_id, left, made)))
}

/// How many pieces of a print counted toward an item could be kept as stock.
pub(super) async fn keepable(tx: &mut Tx, item: Uuid, print: Uuid) -> AppResult<i32> {
    Ok(leftover_of(tx, item, print).await?.map_or(0, |l| l.1))
}

/// Keeps what's left over of a print counted toward an item, as stock of
/// the item's product.
pub async fn keep_leftover(
    pool: &Db,
    by: By,
    order: Uuid,
    item: Uuid,
    print: Uuid,
) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let Some((option, pieces, made)) = leftover_of(&mut tx, item, print).await? else {
        return Err(AppError::Conflict(
            "Nothing of this print is left over to keep.".into(),
        ));
    };
    put(&mut tx, option, Some(print), pieces).await?;
    // The print's cost is shared by all it made, so that has to be known.
    tx.run(
        q("UPDATE prints SET pieces = $2 WHERE id = $1 AND pieces IS NULL")
            .bind(print)
            .bind(made),
    )
    .await?;
    let mut changes = item_named(&mut tx, item).await?;
    changes.insert("print_id".into(), json!([null, print]));
    changes.insert("pieces".into(), json!([null, pieces]));
    history::record(
        &mut tx,
        by,
        "order",
        order,
        Some(order),
        "stock_kept",
        changes,
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

/// Takes `pieces` of an item's product from stock, the oldest first.
pub async fn use_stock(
    pool: &Db,
    by: By,
    order: Uuid,
    item: Uuid,
    pieces: i32,
) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let status: OrderStatus = tx
        .scalar(q("SELECT status FROM orders WHERE id = $1").bind(order))
        .await?;
    if !matches!(
        status,
        OrderStatus::Confirmed | OrderStatus::Printing | OrderStatus::Assembling
    ) {
        return Err(AppError::BadRequest(
            "Stock is taken for an order that's Confirmed, Printing or Assembling.".into(),
        ));
    }
    #[derive(sqlx::FromRow)]
    struct Item {
        product_option_id: Option<Uuid>,
        quantity: i32,
        plates: i32,
        printed_by_hand: i32,
    }
    let i: Item = tx
        .one(
            q(
                "SELECT product_option_id, quantity, plates, printed_by_hand \
               FROM order_items WHERE id = $1",
            )
            .bind(item),
        )
        .await?;
    let option = i
        .product_option_id
        .ok_or_else(|| AppError::BadRequest("Pick the item's product first.".into()))?;
    let plates: Vec<i32> = tx
        .column(
            q(
                "SELECT l.pieces FROM order_item_prints l JOIN prints p ON p.id = l.print_id \
               WHERE l.item_id = $1 AND p.outcome <> 'failed' AND p.awaiting_print = $2",
            )
            .bind(item)
            .bind(false),
        )
        .await?;
    let need = i.quantity - i.printed_by_hand - plates.iter().sum::<i32>() / i.plates.max(1);
    if pieces < 1 || pieces > need {
        return Err(AppError::BadRequest(format!(
            "This item still needs {} pieces.",
            need.max(0)
        )));
    }
    let lots = lots(&mut tx, option).await?;
    let there: i32 = lots.iter().map(|l| l.pieces).sum();
    if there < pieces {
        return Err(AppError::Conflict(format!("Only {there} are in stock.")));
    }
    let mut left = pieces;
    for lot in lots {
        let n = lot.pieces.min(left);
        if n == 0 {
            break;
        }
        left -= n;
        tx.run(
            q("UPDATE product_stock SET pieces = pieces - $2 WHERE id = $1")
                .bind(lot.id)
                .bind(n),
        )
        .await?;
        // An item of several plates counts plates of a print, not pieces.
        let print = lot.print_id.filter(|_| i.plates <= 1);
        match print {
            Some(p) => link(&mut tx, item, p, n).await?,
            None => {
                tx.run(
                    q(
                        "UPDATE order_items SET printed_by_hand = printed_by_hand + $2 \
                       WHERE id = $1",
                    )
                    .bind(item)
                    .bind(n),
                )
                .await?;
            }
        }
        tx.run(
            q(
                "INSERT INTO order_item_stock (id, item_id, option_id, print_id, pieces) \
               VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(new_id())
            .bind(item)
            .bind(option)
            .bind(print)
            .bind(n),
        )
        .await?;
    }
    tx.run(
        q("DELETE FROM product_stock WHERE pieces = 0 AND discarded = 0 AND option_id = $1")
            .bind(option),
    )
    .await?;
    let mut changes = item_named(&mut tx, item).await?;
    changes.insert("pieces".into(), json!([null, pieces]));
    history::record(
        &mut tx,
        by,
        "order",
        order,
        Some(order),
        "stock_used",
        changes,
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

/// Counts `by` more (or fewer) pieces of a print toward an item.
async fn link(tx: &mut Tx, item: Uuid, print: Uuid, by: i32) -> AppResult<()> {
    let was: Option<i32> = tx
        .scalar_opt(
            q("SELECT pieces FROM order_item_prints WHERE item_id = $1 AND print_id = $2")
                .bind(item)
                .bind(print),
        )
        .await?;
    if was.is_some() {
        tx.run(
            q("DELETE FROM order_item_prints WHERE item_id = $1 AND print_id = $2")
                .bind(item)
                .bind(print),
        )
        .await?;
    }
    let pieces = was.unwrap_or(0) + by;
    if pieces > 0 {
        tx.run(
            q("INSERT INTO order_item_prints (item_id, print_id, pieces) VALUES ($1, $2, $3)")
                .bind(item)
                .bind(print)
                .bind(pieces),
        )
        .await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Taken {
    id: Uuid,
    option_id: Uuid,
    print_id: Option<Uuid>,
    pieces: i32,
}

async fn taken(tx: &mut Tx, item: Uuid) -> AppResult<Vec<Taken>> {
    Ok(tx
        .all(
            q(
                "SELECT id, option_id, print_id, pieces FROM order_item_stock \
               WHERE item_id = $1 ORDER BY id",
            )
            .bind(item),
        )
        .await?)
}

/// Puts `pieces` of what an item took back in stock. What the item counts
/// as printed is the caller's to change.
async fn give_back(tx: &mut Tx, t: &Taken, pieces: i32) -> AppResult<()> {
    if pieces >= t.pieces {
        tx.run(q("DELETE FROM order_item_stock WHERE id = $1").bind(t.id))
            .await?;
    } else {
        tx.run(
            q("UPDATE order_item_stock SET pieces = pieces - $2 WHERE id = $1")
                .bind(t.id)
                .bind(pieces),
        )
        .await?;
    }
    put(tx, t.option_id, t.print_id, pieces.min(t.pieces)).await
}

/// Puts back what an item took of one print, now not counted toward it.
pub(super) async fn print_unlinked(tx: &mut Tx, item: Uuid, print: Uuid) -> AppResult<()> {
    for t in taken(tx, item).await? {
        if t.print_id == Some(print) {
            give_back(tx, &t, t.pieces).await?;
        }
    }
    Ok(())
}

/// Puts back what an item took by hand beyond the `pieces` it's now marked
/// printed by hand.
pub(super) async fn marked_by_hand(tx: &mut Tx, item: Uuid, pieces: i32) -> AppResult<()> {
    let by_hand: Vec<Taken> = taken(tx, item)
        .await?
        .into_iter()
        .filter(|t| t.print_id.is_none())
        .collect();
    let mut over = by_hand.iter().map(|t| t.pieces).sum::<i32>() - pieces;
    for t in by_hand.iter().rev() {
        if over <= 0 {
            break;
        }
        let n = t.pieces.min(over);
        give_back(tx, t, n).await?;
        over -= n;
    }
    Ok(())
}

/// Puts back all an item took, before the item goes.
pub(super) async fn item_gone(tx: &mut Tx, item: Uuid) -> AppResult<()> {
    for t in taken(tx, item).await? {
        give_back(tx, &t, t.pieces).await?;
    }
    Ok(())
}

/// Puts back all an item took from stock.
pub async fn return_stock(pool: &Db, by: By, order: Uuid, item: Uuid) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    lock_order(&mut tx, me, order).await?;
    item_of(&mut tx, me, order, item).await?;
    let all = taken(&mut tx, item).await?;
    if all.is_empty() {
        return Err(AppError::Conflict(
            "This item has nothing from stock.".into(),
        ));
    }
    let mut pieces = 0;
    for t in &all {
        match t.print_id {
            Some(p) => link(&mut tx, item, p, -t.pieces).await?,
            None => {
                tx.run(
                    q("UPDATE order_items SET printed_by_hand = \
                       CASE WHEN printed_by_hand > $2 THEN printed_by_hand - $2 ELSE 0 END \
                       WHERE id = $1")
                    .bind(item)
                    .bind(t.pieces),
                )
                .await?;
            }
        }
        give_back(&mut tx, t, t.pieces).await?;
        pieces += t.pieces;
    }
    let mut changes = item_named(&mut tx, item).await?;
    changes.insert("pieces".into(), json!([null, pieces]));
    history::record(
        &mut tx,
        by,
        "order",
        order,
        Some(order),
        "stock_returned",
        changes,
    )
    .await?;
    tx.commit().await?;
    get(pool, me, order).await
}

/// Sets how many of an option are in stock, as counted by hand. More are
/// added without a print, and so without a cost; fewer go from the oldest.
pub async fn set_stock(
    pool: &Db,
    me: Uuid,
    product_id: Uuid,
    option: Uuid,
    pieces: i32,
) -> AppResult<Product> {
    if !(0..=MAX_QUANTITY).contains(&pieces) {
        return Err(AppError::BadRequest(format!(
            "stock is 0 to {MAX_QUANTITY} pieces"
        )));
    }
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    let found: Option<Uuid> = tx
        .scalar_opt(
            q("SELECT id FROM product_options WHERE id = $1 AND product_id = $2 AND owner_id = $3")
                .bind(option)
                .bind(product_id)
                .bind(me),
        )
        .await?;
    if found.is_none() {
        return Err(AppError::NotFound("product option"));
    }
    let lots = lots(&mut tx, option).await?;
    let there: i32 = lots.iter().map(|l| l.pieces).sum();
    if pieces > there {
        put(&mut tx, option, None, pieces - there).await?;
    }
    let mut over = there - pieces;
    for lot in lots {
        if over <= 0 {
            break;
        }
        let n = lot.pieces.min(over);
        over -= n;
        tx.run(
            q(
                "UPDATE product_stock SET pieces = pieces - $2, discarded = discarded + $3 \
               WHERE id = $1",
            )
            .bind(lot.id)
            .bind(n)
            .bind(if lot.print_id.is_some() { n } else { 0 }),
        )
        .await?;
    }
    tx.run(
        q("DELETE FROM product_stock WHERE pieces = 0 AND discarded = 0 AND option_id = $1")
            .bind(option),
    )
    .await?;
    tx.commit().await?;
    product(pool, me, product_id).await
}
