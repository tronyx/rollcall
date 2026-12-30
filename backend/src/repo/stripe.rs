//! An account's Stripe key and the payment links made with it. The key is
//! kept like other saved secrets: encrypted when `SECRET_KEY` is set, and
//! opened here.

use crate::{
    db::{Db, Dec, OptDec, now, q, upsert},
    error::AppResult,
    models::{Order, OrderStatus, StripeAsks, StripeLink, StripeLinkState, StripeStatus},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

/// The saved key, opened. Never sent to a browser. None without one, and
/// after a restore without `SECRET_KEY`.
pub async fn key(pool: &Db, me: Uuid) -> AppResult<Option<String>> {
    let kept: Option<Option<String>> = pool
        .scalar_opt(q("SELECT secret_key FROM stripe_accounts WHERE owner_id = $1").bind(me))
        .await?;
    Ok(crate::secrets::open_opt(kept.flatten()))
}

pub async fn status(pool: &Db, me: Uuid) -> AppResult<StripeStatus> {
    #[derive(sqlx::FromRow)]
    struct Row {
        secret_key: Option<String>,
        key_ending: String,
        live: bool,
        checked_at: Option<DateTime<Utc>>,
        last_error: Option<String>,
    }
    let row: Option<Row> = pool
        .opt(
            q(
                "SELECT secret_key, key_ending, live, checked_at, last_error \
               FROM stripe_accounts WHERE owner_id = $1",
            )
            .bind(me),
        )
        .await?;
    let Some(r) = row else {
        return Ok(StripeStatus::default());
    };
    Ok(StripeStatus {
        connected: crate::secrets::open_opt(r.secret_key).is_some(),
        live: r.live,
        key_ending: Some(r.key_ending),
        open_links: pool
            .scalar(
                q("SELECT count(*) FROM stripe_links WHERE owner_id = $1 \
                   AND state IN ('open', 'closing', 'processing')")
                .bind(me),
            )
            .await?,
        checked_at: r.checked_at,
        last_error: r.last_error,
    })
}

pub async fn save(pool: &Db, me: Uuid, key: &str, live: bool) -> AppResult<()> {
    let sql = upsert(
        pool.backend(),
        "INSERT INTO stripe_accounts (owner_id, secret_key, key_ending, live, created_at) \
         VALUES ($1, $2, $3, $4, $5)",
        "owner_id",
        &["secret_key", "key_ending", "live"],
    );
    pool.run(
        q(sql)
            .bind(me)
            .bind(crate::secrets::seal_opt(Some(key.to_string())))
            .bind(&key[key.len() - 4..])
            .bind(live)
            .bind(now()),
    )
    .await?;
    checked(pool, me, None).await
}

/// How asking Stripe went.
pub async fn checked(pool: &Db, me: Uuid, error: Option<&str>) -> AppResult<()> {
    pool.run(
        q("UPDATE stripe_accounts SET checked_at = $2, last_error = $3 WHERE owner_id = $1")
            .bind(me)
            .bind(now())
            .bind(error),
    )
    .await?;
    Ok(())
}

/// Forgets the key. Links that couldn't be closed are no longer followed.
pub async fn delete(pool: &Db, me: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    tx.run(
        q(
            "UPDATE stripe_links SET state = 'closed' WHERE owner_id = $1 \
           AND state IN ('open', 'closing', 'processing')",
        )
        .bind(me),
    )
    .await?;
    tx.run(q("DELETE FROM stripe_accounts WHERE owner_id = $1").bind(me))
        .await?;
    tx.commit().await?;
    Ok(())
}

/// A link as it's kept.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Link {
    pub id: Uuid,
    pub owner_id: Uuid,
    /// None once the order is deleted.
    pub order_id: Option<Uuid>,
    /// Stripe's id of the link, and of the checkout it was paid in.
    pub link_id: String,
    pub session_id: Option<String>,
    pub url: String,
    #[sqlx(try_from = "Dec")]
    pub amount: Decimal,
    pub currency: String,
    pub asks: StripeAsks,
    pub live: bool,
    pub state: StripeLinkState,
    pub payment_id: Option<Uuid>,
    pub fee_known: bool,
    #[sqlx(try_from = "OptDec")]
    pub refunded: Option<Decimal>,
    pub disputed: bool,
    pub problem: Option<String>,
    pub created_at: DateTime<Utc>,
    pub paid_at: Option<DateTime<Utc>>,
    pub checked_at: Option<DateTime<Utc>>,
}

const COLUMNS: &str = "l.id, l.owner_id, l.order_id, l.link_id, l.session_id, l.url, l.amount, \
                       l.currency, l.asks, l.live, l.state, l.payment_id, l.fee_known, \
                       l.refunded, l.disputed, l.problem, l.created_at, l.paid_at, l.checked_at";

impl Link {
    /// Whether it still asks for what's due.
    pub fn fits(&self, o: &Order) -> bool {
        self.currency.eq_ignore_ascii_case(o.currency.trim()) && self.amount == due(o, self.asks)
    }
}

/// What's left to pay of the balance or the deposit; 0 on a cancelled order.
pub fn due(o: &Order, asks: StripeAsks) -> Decimal {
    if o.status == OrderStatus::Cancelled {
        return Decimal::ZERO;
    }
    match asks {
        StripeAsks::Balance => o.balance.max(Decimal::ZERO),
        StripeAsks::Deposit => o.deposit.as_ref().map(|d| d.due).unwrap_or_default(),
    }
}

/// An order's links, oldest first.
pub async fn for_order(pool: &Db, me: Uuid, order: Uuid) -> AppResult<Vec<Link>> {
    Ok(pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM stripe_links l WHERE l.owner_id = $1 AND l.order_id = $2 \
                 ORDER BY l.created_at, l.id"
            ))
            .bind(me)
            .bind(order),
        )
        .await?)
}

/// The same, as an order shows them: with an address only while it can be
/// paid and asks for what's due.
pub async fn of_order(pool: &Db, me: Uuid, order: &Order) -> AppResult<Vec<StripeLink>> {
    let links = for_order(pool, me, order.id).await?;
    Ok(links
        .into_iter()
        .map(|l| {
            let open = l.state == StripeLinkState::Open;
            let fits = l.fits(order);
            StripeLink {
                id: l.id,
                url: (open && fits).then_some(l.url),
                amount: l.amount,
                currency: l.currency,
                asks: l.asks,
                live: l.live,
                state: if open && !fits {
                    StripeLinkState::Closing
                } else {
                    l.state
                },
                payment_id: l.payment_id,
                refunded: l.refunded,
                disputed: l.disputed,
                problem: l.problem,
                created_at: l.created_at,
                paid_at: l.paid_at,
            }
        })
        .collect())
}

/// One link, as it is now.
pub async fn link(pool: &Db, id: Uuid) -> AppResult<Option<Link>> {
    Ok(pool
        .opt(
            q(format!(
                "SELECT {COLUMNS} FROM stripe_links l WHERE l.id = $1"
            ))
            .bind(id),
        )
        .await?)
}

/// The links of an account that can still be paid.
pub async fn unfinished(pool: &Db, me: Uuid) -> AppResult<Vec<Link>> {
    Ok(pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM stripe_links l WHERE l.owner_id = $1 \
                 AND l.state IN ('open', 'closing', 'processing') ORDER BY l.created_at, l.id"
            ))
            .bind(me),
        )
        .await?)
}

/// The links to look at now and then, with when their order last changed:
/// the unfinished ones, and those paid since `since`.
pub async fn followed(
    pool: &Db,
    since: DateTime<Utc>,
) -> AppResult<Vec<(Link, Option<DateTime<Utc>>)>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        link: Link,
        order_changed: Option<DateTime<Utc>>,
    }
    let rows: Vec<Row> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS}, o.updated_at AS order_changed FROM stripe_links l \
                 JOIN stripe_accounts a ON a.owner_id = l.owner_id \
                 LEFT JOIN orders o ON o.id = l.order_id \
                 WHERE a.secret_key IS NOT NULL \
                 AND (l.state IN ('open', 'closing', 'processing') \
                      OR (l.state = 'paid' AND l.paid_at >= $1)) \
                 ORDER BY l.owner_id, l.created_at, l.id"
            ))
            .bind(since),
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.link, r.order_changed))
        .collect())
}

pub async fn add(pool: &Db, l: &Link) -> AppResult<()> {
    pool.run(
        q(
            "INSERT INTO stripe_links (id, owner_id, order_id, link_id, url, amount, currency, \
                                       asks, live, state, created_at, checked_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(l.id)
        .bind(l.owner_id)
        .bind(l.order_id)
        .bind(&l.link_id)
        .bind(&l.url)
        .bind(l.amount)
        .bind(&l.currency)
        .bind(l.asks)
        .bind(l.live)
        .bind(l.state)
        .bind(l.created_at)
        .bind(l.checked_at),
    )
    .await?;
    Ok(())
}

/// Moves a link on, unless it was paid meanwhile.
pub async fn set_state(
    pool: &Db,
    id: Uuid,
    state: StripeLinkState,
    problem: Option<&str>,
) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE stripe_links SET state = $2, problem = coalesce($3, problem) \
           WHERE id = $1 AND state <> 'paid'",
        )
        .bind(id)
        .bind(state)
        .bind(problem),
    )
    .await?;
    Ok(())
}

pub async fn set_session(pool: &Db, id: Uuid, session: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE stripe_links SET session_id = $2 WHERE id = $1")
            .bind(id)
            .bind(session),
    )
    .await?;
    Ok(())
}

pub async fn fee_known(pool: &Db, id: Uuid) -> AppResult<()> {
    pool.run(q("UPDATE stripe_links SET fee_known = TRUE WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// What happened at Stripe to a payment that was taken.
pub async fn set_after(
    pool: &Db,
    id: Uuid,
    refunded: Option<Decimal>,
    disputed: bool,
) -> AppResult<()> {
    pool.run(
        q("UPDATE stripe_links SET refunded = $2, disputed = $3 WHERE id = $1")
            .bind(id)
            .bind(refunded)
            .bind(disputed),
    )
    .await?;
    Ok(())
}

/// That a link was looked at. `at` is from before the look, so an order
/// changed during it is looked at again.
pub async fn looked(pool: &Db, id: Uuid, at: DateTime<Utc>) -> AppResult<()> {
    pool.run(
        q("UPDATE stripe_links SET checked_at = $2 WHERE id = $1")
            .bind(id)
            .bind(at),
    )
    .await?;
    Ok(())
}
