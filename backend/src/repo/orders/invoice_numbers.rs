//! Invoice numbers: a shop's own count, given to an order the first time
//! it's past Quote (and not cancelled), and kept by it from then on. So a
//! shop's invoices have no gaps, and no number is given twice.

use super::*;

/// Gives order `id` of shop `me` the next invoice number, if it's past
/// Quote and has none yet, and the date to pay it by, which it returns when
/// it set one.
pub(super) async fn give(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<Option<NaiveDate>> {
    let (status, has): (OrderStatus, Option<i32>) = tx
        .one(q("SELECT status, invoice_number FROM orders WHERE id = $1").bind(id))
        .await?;
    if has.is_some() || matches!(status, OrderStatus::Quote | OrderStatus::Cancelled) {
        return Ok(None);
    }
    let n = next(tx, me).await?;
    tx.run(
        q("UPDATE orders SET invoice_number = $2 WHERE id = $1")
            .bind(id)
            .bind(n),
    )
    .await?;
    pay_by(tx, me, id).await
}

/// Dates when an order is to be paid by, counting from today: the days its
/// customer has, or else the shop's usual. One paid already, or with a date
/// of its own, is left as it is.
async fn pay_by(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<Option<NaiveDate>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        payment_due_on: Option<NaiveDate>,
        paid_at: Option<DateTime<Utc>>,
        payment_days: Option<i32>,
    }
    let o: Row = tx
        .one(
            q(
                "SELECT o.payment_due_on, o.paid_at, c.payment_days FROM orders o \
               LEFT JOIN customers c ON c.id = o.customer_id WHERE o.id = $1",
            )
            .bind(id),
        )
        .await?;
    if o.payment_due_on.is_some() || o.paid_at.is_some() {
        return Ok(None);
    }
    let days = match o.payment_days {
        Some(d) => Some(d),
        None => tx
            .scalar_opt::<Option<i32>>(
                q("SELECT invoice_payment_days FROM user_settings WHERE user_id = $1").bind(me),
            )
            .await?
            .flatten(),
    };
    let Some(days) = days else { return Ok(None) };
    let on = now().date_naive() + chrono::Duration::days(i64::from(days));
    tx.run(
        q("UPDATE orders SET payment_due_on = $2 WHERE id = $1")
            .bind(id)
            .bind(on),
    )
    .await?;
    Ok(Some(on))
}

/// The most days there are to pay an invoice.
const MAX_PAYMENT_DAYS: i32 = 365;

/// How many days there are to pay an invoice, or an error.
pub(super) fn payment_days(days: Option<i32>) -> AppResult<Option<i32>> {
    if days.is_some_and(|d| !(0..=MAX_PAYMENT_DAYS).contains(&d)) {
        return Err(AppError::BadRequest(format!(
            "an invoice is paid within 0 to {MAX_PAYMENT_DAYS} days"
        )));
    }
    Ok(days)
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
