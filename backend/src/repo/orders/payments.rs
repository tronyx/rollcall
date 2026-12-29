//! Payments on an order, and the ways to pay an account offers.

use super::{
    history::{self, By},
    *,
};
use serde_json::json;

/// The most payments one order holds.
const MAX_PAYMENTS: usize = 500;

#[derive(sqlx::FromRow)]
struct Sum {
    #[sqlx(try_from = "OptDec")]
    v: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct Charges {
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
}

/// What the order comes to (its total less what its credit notes took
/// back) and what has been paid toward it, less refunds.
pub(super) async fn owed(tx: &mut Tx, id: Uuid) -> AppResult<(Decimal, Decimal)> {
    let items: Sum = tx
        .one(
            q("SELECT sum(quantity * unit_price) AS v FROM order_items WHERE order_id = $1")
                .bind(id),
        )
        .await?;
    let c: Charges = tx
        .one(q("SELECT discount, shipping, tax FROM orders WHERE id = $1").bind(id))
        .await?;
    // Paid less refunded, leaving out what was voided.
    let paid: Sum = tx
        .one(
            q(
                "SELECT sum(CASE WHEN kind = 'refund' THEN -amount ELSE amount END) AS v \
               FROM order_payments WHERE order_id = $1 AND voided_at IS NULL",
            )
            .bind(id),
        )
        .await?;
    let credited = super::credits::credited(tx, id).await?;
    let total =
        (items.v.unwrap_or_default() - c.discount + c.shipping + c.tax - credited).round_dp(2);
    Ok((total, paid.v.unwrap_or_default().round_dp(2)))
}

/// Notes when the payments first covered the total, or clears it while
/// something is owed.
pub(super) async fn settle(tx: &mut Tx, id: Uuid, at: DateTime<Utc>) -> AppResult<()> {
    let (total, paid) = owed(tx, id).await?;
    let covered = paid > Decimal::ZERO && paid >= total;
    tx.run(
        q(
            "UPDATE orders SET paid_at = CASE WHEN $2 THEN coalesce(paid_at, $3) ELSE NULL END \
           WHERE id = $1",
        )
        .bind(id)
        .bind(covered)
        .bind(at),
    )
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_payment(
    tx: &mut Tx,
    by: By,
    order: Uuid,
    kind: PaymentKind,
    amount: Decimal,
    method: Option<String>,
    paid_on: NaiveDate,
    note: Option<String>,
) -> AppResult<Uuid> {
    let id = new_id();
    let changes = history::diff(
        &json!({}),
        &history::payment_fields(kind, amount, method.as_deref(), paid_on, note.as_deref()),
    );
    history::record(tx, by, "payment", id, Some(order), "created", changes).await?;
    tx.run(
        q(
            "INSERT INTO order_payments (id, order_id, amount, method, paid_on, note, created_at, \
                                         kind) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id)
        .bind(order)
        .bind(amount)
        .bind(method)
        .bind(paid_on)
        .bind(note)
        .bind(now())
        .bind(kind),
    )
    .await?;
    Ok(id)
}

/// Locks the order's row until the transaction ends, by writing it, and
/// fails unless the order is yours. Every change to an order, its items or
/// its payments takes this lock as its first statement, so two changes at
/// once queue one behind the other: neither reads a balance the other is
/// about to change (PostgreSQL, MySQL), and on SQLite the transaction is a
/// writer from the start, so it waits its turn rather than failing with
/// "database is locked" when it tries to become one.
pub(super) async fn lock_order(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = tx
        .run(
            // Every change moves the version on, so a stale save shows.
            q("UPDATE orders SET updated_at = $3, version = version + 1 \
               WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("order"));
    }
    Ok(())
}

/// Locks the account's row until the transaction ends, by writing it: for
/// numbering a new order (the highest number plus one) and counting payment
/// methods, where two requests at once would otherwise read the same count.
pub(super) async fn lock_account(tx: &mut Tx, me: Uuid) -> AppResult<()> {
    tx.run(q("UPDATE users SET updated_at = updated_at WHERE id = $1").bind(me))
        .await?;
    Ok(())
}

/// Records money paid toward the order, or a refund of some of what was
/// paid (at most all of it).
pub async fn add_payment(pool: &Db, by: By, id: Uuid, input: &NewPayment) -> AppResult<Order> {
    let me = by.shop;
    let amount = money(input.amount, "a payment")?;
    if amount <= Decimal::ZERO {
        return Err(AppError::BadRequest("a payment is more than 0".into()));
    }
    let method = text(input.method.as_deref(), "the payment method", 100)?;
    let note = text(input.note.as_deref(), "a note", 500)?;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM order_payments WHERE order_id = $1").bind(id))
        .await?;
    if count as usize >= MAX_PAYMENTS {
        return Err(AppError::BadRequest(format!(
            "an order holds at most {MAX_PAYMENTS} payments"
        )));
    }
    if input.kind == PaymentKind::Refund {
        let (_, paid) = owed(&mut tx, id).await?;
        if amount > paid {
            return Err(AppError::BadRequest(format!(
                "A refund is at most what was paid: {paid}."
            )));
        }
    }
    let at = now();
    let paid_on = input.paid_on.unwrap_or_else(|| at.date_naive());
    insert_payment(&mut tx, by, id, input.kind, amount, method, paid_on, note).await?;
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

/// Voids a payment or refund: it stays on the order, but no longer counts.
/// A payment can't be voided while the refunds would come to more than
/// what's left paid.
pub async fn void_payment(pool: &Db, by: By, id: Uuid, payment: Uuid) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    #[derive(sqlx::FromRow)]
    struct Was {
        kind: PaymentKind,
        #[sqlx(try_from = "Dec")]
        amount: Decimal,
        voided_at: Option<DateTime<Utc>>,
    }
    let was: Option<Was> = tx
        .opt(
            q(
                "SELECT coalesce(kind, 'payment') AS kind, amount, voided_at FROM order_payments \
               WHERE id = $1 AND order_id = $2",
            )
            .bind(payment)
            .bind(id),
        )
        .await?;
    let Some(was) = was else {
        return Err(AppError::NotFound("payment"));
    };
    if was.voided_at.is_some() {
        return Err(AppError::BadRequest(
            "That payment is already voided.".into(),
        ));
    }
    if was.kind == PaymentKind::Payment {
        let (_, paid) = owed(&mut tx, id).await?;
        if paid - was.amount < Decimal::ZERO {
            return Err(AppError::BadRequest(
                "Refunds came out of this payment. Void them first.".into(),
            ));
        }
    }
    let at = now();
    tx.run(
        q("UPDATE order_payments SET voided_at = $2, voided_by = $3 WHERE id = $1")
            .bind(payment)
            .bind(at)
            .bind(by.actor),
    )
    .await?;
    // Which one it was, as well as that it was voided.
    let mut changes = history::change("voided", json!(false), json!(true));
    let amount = json!(history::num(was.amount));
    changes.insert("amount".into(), json!([amount, amount]));
    changes.insert("kind".into(), json!([was.kind, was.kind]));
    history::record(&mut tx, by, "payment", payment, Some(id), "voided", changes).await?;
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

// -----------------------------------------------------------------------------
// Payment methods
// -----------------------------------------------------------------------------

/// The most payment methods an account keeps.
const MAX_METHODS: i64 = 50;

const METHOD_COLUMNS: &str =
    "id, name, details, surcharge_pct, surcharge_flat, recommended, on_invoices";

pub async fn payment_methods(pool: &Db, me: Uuid) -> AppResult<Vec<PaymentMethod>> {
    Ok(pool
        .all(
            q(format!(
                "SELECT {METHOD_COLUMNS} FROM payment_methods WHERE owner_id = $1 \
                 ORDER BY sort_order, created_at, id"
            ))
            .bind(me),
        )
        .await?)
}

struct CleanMethod {
    name: String,
    details: Option<String>,
    surcharge_pct: Decimal,
    surcharge_flat: Decimal,
}

fn clean_method(input: &NewPaymentMethod) -> AppResult<CleanMethod> {
    let name = text(Some(&input.name), "a payment method's name", 100)?
        .ok_or_else(|| AppError::BadRequest("a payment method needs a name".into()))?;
    let pct = input.surcharge_pct.round_dp(2);
    if pct < Decimal::ZERO || pct > Decimal::ONE_HUNDRED {
        return Err(AppError::BadRequest("a surcharge is 0 to 100%".into()));
    }
    Ok(CleanMethod {
        name,
        details: text(input.details.as_deref(), "a payment method's details", 500)?,
        surcharge_pct: pct,
        surcharge_flat: money(input.surcharge_flat, "a surcharge")?,
    })
}

async fn method(pool: &Db, me: Uuid, id: Uuid) -> AppResult<PaymentMethod> {
    pool.opt(
        q(format!(
            "SELECT {METHOD_COLUMNS} FROM payment_methods WHERE owner_id = $1 AND id = $2"
        ))
        .bind(me)
        .bind(id),
    )
    .await?
    .ok_or(AppError::NotFound("payment method"))
}

pub async fn add_payment_method(
    pool: &Db,
    me: Uuid,
    input: &NewPaymentMethod,
) -> AppResult<PaymentMethod> {
    let m = clean_method(input)?;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM payment_methods WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_METHODS {
        return Err(AppError::BadRequest(format!(
            "you can keep at most {MAX_METHODS} payment methods"
        )));
    }
    let last: i32 = tx
        .scalar(
            q("SELECT coalesce(max(sort_order), -1) FROM payment_methods WHERE owner_id = $1")
                .bind(me),
        )
        .await?;
    let id = new_id();
    tx.run(
        q(r#"
        INSERT INTO payment_methods (id, owner_id, name, details, surcharge_pct, surcharge_flat,
                                     recommended, on_invoices, sort_order, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#)
        .bind(id)
        .bind(me)
        .bind(m.name)
        .bind(m.details)
        .bind(m.surcharge_pct)
        .bind(m.surcharge_flat)
        .bind(input.recommended)
        .bind(input.on_invoices)
        .bind(last + 1)
        .bind(now()),
    )
    .await?;
    tx.commit().await?;
    method(pool, me, id).await
}

pub async fn update_payment_method(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &NewPaymentMethod,
) -> AppResult<PaymentMethod> {
    let m = clean_method(input)?;
    let changed = pool
        .run(
            q(r#"
            UPDATE payment_methods SET name = $3, details = $4, surcharge_pct = $5,
                                       surcharge_flat = $6, recommended = $7, on_invoices = $8
            WHERE id = $1 AND owner_id = $2
            "#)
            .bind(id)
            .bind(me)
            .bind(m.name)
            .bind(m.details)
            .bind(m.surcharge_pct)
            .bind(m.surcharge_flat)
            .bind(input.recommended)
            .bind(input.on_invoices),
        )
        .await?;
    if changed == 0 {
        return Err(AppError::NotFound("payment method"));
    }
    method(pool, me, id).await
}

/// Payments made this way keep its name.
pub async fn delete_payment_method(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let gone = pool
        .run(
            q("DELETE FROM payment_methods WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if gone == 0 {
        return Err(AppError::NotFound("payment method"));
    }
    Ok(())
}
