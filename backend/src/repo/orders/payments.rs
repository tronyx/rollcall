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
    fee: Option<Decimal>,
) -> AppResult<Uuid> {
    let id = new_id();
    let mut changes = history::diff(
        &json!({}),
        &history::payment_fields(kind, amount, method.as_deref(), paid_on, note.as_deref()),
    );
    if let Some(fee) = fee {
        changes.extend(history::change("fee", json!(null), history::num(fee)));
    }
    history::record(tx, by, "payment", id, Some(order), "created", changes).await?;
    tx.run(
        q(
            "INSERT INTO order_payments (id, order_id, amount, method, paid_on, note, created_at, \
                                         kind, fee) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(order)
        .bind(amount)
        .bind(method)
        .bind(paid_on)
        .bind(note)
        .bind(now())
        .bind(kind)
        .bind(fee),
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

/// A payment's fee: 0 to all of it.
fn fee_of(fee: Decimal, amount: Decimal) -> AppResult<Decimal> {
    let fee = money(fee, "a fee")?;
    if fee > amount {
        return Err(AppError::BadRequest(
            "a fee is at most the payment it's kept from".into(),
        ));
    }
    Ok(fee)
}

/// What paying `amount` by the shop's method of this name costs, or None
/// when there's no such method, or it has no fee.
async fn usual_fee(
    tx: &mut Tx,
    me: Uuid,
    method: Option<&str>,
    amount: Decimal,
) -> AppResult<Option<Decimal>> {
    let Some(name) = method else { return Ok(None) };
    #[derive(sqlx::FromRow)]
    struct Fee {
        name: String,
        #[sqlx(try_from = "OptDec")]
        fee_pct: Option<Decimal>,
        #[sqlx(try_from = "OptDec")]
        fee_flat: Option<Decimal>,
    }
    let all: Vec<Fee> = tx
        .all(
            q(
                "SELECT name, fee_pct, fee_flat FROM payment_methods WHERE owner_id = $1 \
               ORDER BY sort_order, created_at, id",
            )
            .bind(me),
        )
        .await?;
    let name = name.to_lowercase();
    let fee = all
        .into_iter()
        .find(|m| m.name.to_lowercase() == name)
        .map(|m| {
            amount * m.fee_pct.unwrap_or_default() / Decimal::ONE_HUNDRED
                + m.fee_flat.unwrap_or_default()
        })
        .map(|fee| cents(fee).min(amount));
    Ok(fee.filter(|f| !f.is_zero()))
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
    let given = match (input.fee, input.kind) {
        (Some(_), PaymentKind::Refund) => {
            return Err(AppError::BadRequest(
                "A refund has no fee. Change the fee of the payment it came out of.".into(),
            ));
        }
        (Some(fee), _) => Some(fee_of(fee, amount)?),
        (None, _) => None,
    };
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
    let fee = match (given, input.kind) {
        (None, PaymentKind::Payment) => usual_fee(&mut tx, me, method.as_deref(), amount).await?,
        (given, _) => given,
    };
    insert_payment(
        &mut tx, by, id, input.kind, amount, method, paid_on, note, fee,
    )
    .await?;
    settle(&mut tx, id, at).await?;
    tx.commit().await?;
    get(pool, me, id).await
}

/// What Stripe took on one of its links.
pub struct StripeTook {
    /// The row in `stripe_links`.
    pub link: Uuid,
    pub amount: Decimal,
    /// Such as "USD".
    pub currency: String,
    pub paid_on: NaiveDate,
    /// Stripe's fee, once it's known.
    pub fee: Option<Decimal>,
    pub live: bool,
}

/// Records what was paid on a Stripe link, once: false when it already is.
/// The link is marked paid with it.
pub async fn stripe_paid(pool: &Db, by: By, id: Uuid, t: &StripeTook) -> AppResult<bool> {
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, by.shop, id).await?;
    let at = now();
    let currency: String = tx
        .scalar(q("SELECT currency FROM orders WHERE id = $1").bind(id))
        .await?;
    let same = currency.trim().eq_ignore_ascii_case(&t.currency);
    let problem = (!same).then(|| {
        format!(
            "{:.2} {} was paid at Stripe, but the order is in {currency} now. Record the \
             payment yourself.",
            t.amount, t.currency
        )
    });
    let marked = tx
        .run(
            q(
                "UPDATE stripe_links SET state = 'paid', paid_at = $2, fee_known = $3, \
                                         problem = $4 \
                 WHERE id = $1 AND state <> 'paid'",
            )
            .bind(t.link)
            .bind(at)
            .bind(t.fee.is_some() || !same)
            .bind(problem),
        )
        .await?;
    if marked == 0 {
        return Ok(false);
    }
    if same {
        let payment = insert_payment(
            &mut tx,
            by,
            id,
            PaymentKind::Payment,
            t.amount,
            Some(crate::stripe::SOURCE.into()),
            t.paid_on,
            (!t.live).then(|| "Test payment: no real money".into()),
            t.fee,
        )
        .await?;
        tx.run(
            q("UPDATE stripe_links SET payment_id = $2 WHERE id = $1")
                .bind(t.link)
                .bind(payment),
        )
        .await?;
        settle(&mut tx, id, at).await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Sets what was kept of a payment, or that it isn't known.
pub async fn set_payment_fee(
    pool: &Db,
    by: By,
    id: Uuid,
    payment: Uuid,
    fee: Option<Decimal>,
) -> AppResult<Order> {
    let me = by.shop;
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, me, id).await?;
    #[derive(sqlx::FromRow)]
    struct Was {
        kind: PaymentKind,
        #[sqlx(try_from = "Dec")]
        amount: Decimal,
        voided_at: Option<DateTime<Utc>>,
        #[sqlx(try_from = "OptDec")]
        fee: Option<Decimal>,
    }
    let was: Was = tx
        .opt(
            q(
                "SELECT coalesce(kind, 'payment') AS kind, amount, voided_at, fee \
               FROM order_payments WHERE id = $1 AND order_id = $2",
            )
            .bind(payment)
            .bind(id),
        )
        .await?
        .ok_or(AppError::NotFound("payment"))?;
    if was.kind == PaymentKind::Refund {
        return Err(AppError::BadRequest("A refund has no fee.".into()));
    }
    if was.voided_at.is_some() {
        return Err(AppError::BadRequest("That payment is voided.".into()));
    }
    let fee = fee.map(|f| fee_of(f, was.amount)).transpose()?;
    if fee != was.fee {
        write_fee(&mut tx, by, id, payment, was.amount, was.fee, fee).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Puts what Etsy kept of an order on its payment: the `processing` fee read
/// from Etsy, or None while Etsy names none, and what your rates come to. A
/// fee typed by hand stays. Gives whether it changed.
pub async fn etsy_fee(pool: &Db, by: By, id: Uuid, processing: Option<Decimal>) -> AppResult<bool> {
    #[derive(sqlx::FromRow)]
    struct Known {
        #[sqlx(try_from = "OptDec")]
        etsy_fee_rest: Option<Decimal>,
        #[sqlx(try_from = "OptDec")]
        etsy_fee: Option<Decimal>,
    }
    #[derive(sqlx::FromRow)]
    struct Paid {
        id: Uuid,
        #[sqlx(try_from = "Dec")]
        amount: Decimal,
        #[sqlx(try_from = "OptDec")]
        fee: Option<Decimal>,
    }
    let known = "SELECT etsy_fee_rest, etsy_fee FROM orders WHERE id = $1 AND owner_id = $2";
    let k: Option<Known> = pool.opt(q(known).bind(id).bind(by.shop)).await?;
    // Nothing new, which leaves the order and its version alone.
    let Some(rest) = k.as_ref().and_then(|k| k.etsy_fee_rest) else {
        return Ok(false);
    };
    if processing.is_none() && k.is_some_and(|k| k.etsy_fee.is_some()) {
        return Ok(false);
    }
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, by.shop, id).await?;
    let k: Known = tx.one(q(known).bind(id).bind(by.shop)).await?;
    let paid: Option<Paid> = tx
        .opt(
            q(
                "SELECT id, amount, fee FROM order_payments WHERE order_id = $1 \
               AND voided_at IS NULL AND coalesce(kind, 'payment') = 'payment' \
               ORDER BY created_at, id LIMIT 1",
            )
            .bind(id),
        )
        .await?;
    let fee = rest + processing.unwrap_or_default();
    let mut changed = false;
    if let Some(p) = &paid {
        let fee = fee.min(p.amount);
        let had = p.fee.unwrap_or_default();
        if had == k.etsy_fee.unwrap_or_default() && fee != had {
            write_fee(&mut tx, by, id, p.id, p.amount, p.fee, Some(fee)).await?;
            changed = true;
        }
    }
    tx.run(
        q("UPDATE orders SET etsy_fee = $2, etsy_fee_rest = $3 WHERE id = $1")
            .bind(id)
            .bind(paid.map_or(fee, |p| fee.min(p.amount)))
            .bind(processing.is_none().then_some(rest)),
    )
    .await?;
    tx.commit().await?;
    Ok(changed)
}

/// Writes a payment's fee, and that it changed.
async fn write_fee(
    tx: &mut Tx,
    by: By,
    order: Uuid,
    payment: Uuid,
    amount: Decimal,
    was: Option<Decimal>,
    fee: Option<Decimal>,
) -> AppResult<()> {
    tx.run(
        q("UPDATE order_payments SET fee = $2 WHERE id = $1")
            .bind(payment)
            .bind(fee),
    )
    .await?;
    let mut changes = history::change(
        "fee",
        json!(was.map(history::num)),
        json!(fee.map(history::num)),
    );
    // Which payment it was.
    let amount = history::num(amount);
    changes.insert("amount".into(), json!([amount, amount]));
    history::record(tx, by, "payment", payment, Some(order), "changed", changes).await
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

const METHOD_COLUMNS: &str = "id, name, details, link, surcharge_pct, surcharge_flat, coalesce(fee_pct, 0) AS fee_pct, \
     coalesce(fee_flat, 0) AS fee_flat, recommended, on_invoices";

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
    link: Option<String>,
    surcharge_pct: Decimal,
    surcharge_flat: Decimal,
    fee_pct: Option<Decimal>,
    fee_flat: Option<Decimal>,
}

/// A payment link as it's kept: an https address, as it's opened by whoever
/// has the invoice, where only `{amount}` and `{currency}` are filled in.
fn clean_link(link: Option<&str>) -> AppResult<Option<String>> {
    let Some(link) = text(link, "a payment link", 500)? else {
        return Ok(None);
    };
    let filled = link
        .replace("{amount}", "25.00")
        .replace("{currency}", "USD");
    if filled.contains(['{', '}']) {
        return Err(AppError::BadRequest(
            "A payment link can only have {amount} and {currency} filled in.".into(),
        ));
    }
    let address = url::Url::parse(&filled)
        .ok()
        .filter(|u| u.username().is_empty() && u.password().is_none());
    let (Some(rest), Some(_), false) = (
        link.strip_prefix("https://"),
        address,
        link.contains(char::is_whitespace),
    ) else {
        return Err(AppError::BadRequest(
            "A payment link is a web address that starts with https://.".into(),
        ));
    };
    // The site itself is never filled in.
    if rest
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|site| site.contains('{'))
    {
        return Err(AppError::BadRequest(
            "Put {amount} and {currency} after the site's name in a payment link.".into(),
        ));
    }
    Ok(Some(link))
}

fn clean_method(input: &NewPaymentMethod) -> AppResult<CleanMethod> {
    let name = text(Some(&input.name), "a payment method's name", 100)?
        .ok_or_else(|| AppError::BadRequest("a payment method needs a name".into()))?;
    let pct = input.surcharge_pct.round_dp(2);
    if pct < Decimal::ZERO || pct > Decimal::ONE_HUNDRED {
        return Err(AppError::BadRequest("a surcharge is 0 to 100%".into()));
    }
    let fee_pct = input.fee_pct.map(|p| p.round_dp(2));
    if fee_pct.is_some_and(|p| p < Decimal::ZERO || p > Decimal::ONE_HUNDRED) {
        return Err(AppError::BadRequest("a fee is 0 to 100%".into()));
    }
    Ok(CleanMethod {
        fee_pct,
        fee_flat: input.fee_flat.map(|f| money(f, "a fee")).transpose()?,
        name,
        details: text(input.details.as_deref(), "a payment method's details", 500)?,
        link: clean_link(input.link.as_deref())?,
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
                                     recommended, on_invoices, sort_order, created_at,
                                     fee_pct, fee_flat, link)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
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
        .bind(now())
        .bind(m.fee_pct)
        .bind(m.fee_flat)
        .bind(m.link),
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
                                       surcharge_flat = $6, recommended = $7, on_invoices = $8,
                                       fee_pct = coalesce($9, fee_pct),
                                       fee_flat = coalesce($10, fee_flat),
                                       link = CASE WHEN $11 THEN $12 ELSE link END
            WHERE id = $1 AND owner_id = $2
            "#)
            .bind(id)
            .bind(me)
            .bind(m.name)
            .bind(m.details)
            .bind(m.surcharge_pct)
            .bind(m.surcharge_flat)
            .bind(input.recommended)
            .bind(input.on_invoices)
            .bind(m.fee_pct)
            .bind(m.fee_flat)
            .bind(input.link.is_some())
            .bind(m.link),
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
