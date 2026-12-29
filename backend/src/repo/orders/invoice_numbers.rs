//! Invoice numbers: a shop's own count, given to an order the first time
//! it's past Quote (and not cancelled), and kept by it from then on. So a
//! shop's invoices have no gaps, and no number is given twice.

use super::*;

/// Gives order `id` of shop `me` the next invoice number, if it's past
/// Quote and has none yet.
pub(super) async fn give(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<()> {
    let (status, has): (OrderStatus, Option<i32>) = tx
        .one(q("SELECT status, invoice_number FROM orders WHERE id = $1").bind(id))
        .await?;
    if has.is_some() || matches!(status, OrderStatus::Quote | OrderStatus::Cancelled) {
        return Ok(());
    }
    let n = next(tx, me).await?;
    tx.run(
        q("UPDATE orders SET invoice_number = $2 WHERE id = $1")
            .bind(id)
            .bind(n),
    )
    .await?;
    Ok(())
}

/// Takes the shop's next invoice number: one past what it has counted, or
/// past its highest where that's ahead (an older backup restored).
async fn next(tx: &mut Tx, me: Uuid) -> AppResult<i32> {
    let highest: i32 = tx
        .scalar(
            q("SELECT coalesce(max(invoice_number), 0) FROM orders WHERE owner_id = $1").bind(me),
        )
        .await?;
    let counted: Option<Option<i32>> = tx
        .scalar_opt(q("SELECT last_invoice FROM order_numbers WHERE owner_id = $1").bind(me))
        .await?;
    let n = highest.max(counted.flatten().unwrap_or(0)) + 1;
    if counted.is_some() {
        tx.run(
            q("UPDATE order_numbers SET last_invoice = $2 WHERE owner_id = $1")
                .bind(me)
                .bind(n),
        )
        .await?;
    } else {
        tx.run(
            q(
                "INSERT INTO order_numbers (owner_id, last_number, last_invoice) \
               VALUES ($1, 0, $2)",
            )
            .bind(me)
            .bind(n),
        )
        .await?;
    }
    Ok(n)
}

/// After a restore: orders from a backup older than invoice numbers get
/// theirs, shop by shop in the order of their order numbers, after any
/// the shop already has.
pub(crate) async fn number_missing(tx: &mut Tx) -> AppResult<()> {
    let missing: Vec<(Uuid, Uuid)> = tx
        .all(q(
            "SELECT owner_id, id FROM orders WHERE invoice_number IS NULL \
             AND status NOT IN ('quote', 'cancelled') ORDER BY owner_id, number",
        ))
        .await?;
    for (me, id) in missing {
        let n = next(tx, me).await?;
        tx.run(
            q("UPDATE orders SET invoice_number = $2 WHERE id = $1")
                .bind(id)
                .bind(n),
        )
        .await?;
    }
    Ok(())
}
