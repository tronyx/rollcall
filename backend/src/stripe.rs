//! Stripe: a payment link for what an order asks for, which records its own
//! payment.
//!
//! You save a restricted key in Settings › Shop. A link is made when you ask
//! for one, for the balance or the deposit, and takes one payment. Rollcall
//! asks Stripe every few minutes whether it was paid, so nothing has to
//! reach Rollcall from outside. The payment is recorded once the money is
//! in, with the fee Stripe took. A link that no longer asks for what's due
//! is closed. Refunds and disputes are pointed out and never recorded, and
//! Rollcall never gives money back. Stripe is told the amount and the
//! invoice's or order's number, and nothing about the customer.

use crate::{
    channel::clip,
    db::{Db, new_id, now},
    error::{AppError, AppResult},
    events::{Change, Events},
    models::{Order, OrderStatus, StripeAsks, StripeLinkState, StripeStatus},
    repo::{
        orders::{self, By, StripeTook},
        stripe::{self as repo, Link},
    },
};
use chrono::{DateTime, Duration as Days, Utc};
use futures_util::StreamExt;
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, RwLock},
    time::Duration,
};
use uuid::Uuid;

/// What a payment Stripe took is called, as its method and in the history.
pub const SOURCE: &str = "Stripe";
const API: &str = "https://api.stripe.com";
/// The version of the API this is written for.
const VERSION: &str = "2026-12-16.endive";
/// How often the links are gone through. Each is asked about less often.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How long a paid link is watched for refunds and disputes.
const WATCH_DAYS: i64 = 120;
/// How many accounts are asked about at the same time.
const AT_ONCE: usize = 4;
/// What's asked along with a checkout: the payment, and the fee in it.
const EXPAND: &str = "payment_intent.latest_charge.balance_transaction";

/// Servers in place of Stripe, by key. For tests.
static SERVERS: LazyLock<RwLock<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Sends what's asked with this key to another server. For tests.
#[doc(hidden)]
pub fn use_server(key: &str, base: &str) {
    SERVERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key.to_string(), base.to_string());
}

fn bad(why: impl Into<String>) -> AppError {
    AppError::BadRequest(why.into())
}

// -----------------------------------------------------------------------------
// Asking Stripe
// -----------------------------------------------------------------------------

/// Why Stripe didn't do something.
struct Refused {
    /// 0 when it couldn't be reached.
    status: u16,
    why: String,
}

impl From<Refused> for AppError {
    fn from(r: Refused) -> Self {
        bad(r.why)
    }
}

struct Client {
    http: reqwest::Client,
    base: String,
    key: String,
}

impl Client {
    fn new(key: &str) -> Self {
        static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
            reqwest::Client::builder()
                .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(30))
                // The key stays with Stripe.
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("an HTTP client")
        });
        let other = SERVERS
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned();
        Self {
            http: HTTP.clone(),
            base: other.unwrap_or_else(|| API.into()),
            key: key.into(),
        }
    }

    /// The account's saved key, ready to use.
    async fn of(pool: &Db, me: Uuid) -> AppResult<Self> {
        let key = repo::key(pool, me)
            .await?
            .ok_or_else(|| bad("Save your Stripe key first, in Settings › Shop."))?;
        Ok(Self::new(&key))
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Refused> {
        self.send(self.http.get(self.at(path)).query(query)).await
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        form: &[(&str, String)],
    ) -> Result<T, Refused> {
        self.send(self.http.post(self.at(path)).form(form)).await
    }

    fn at(&self, path: &str) -> String {
        format!("{}/v1/{path}", self.base)
    }

    async fn send<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T, Refused> {
        let gone = |e: reqwest::Error| {
            tracing::warn!("Stripe: {}", e.without_url());
            Refused {
                status: 0,
                why: "Couldn't reach Stripe. Try again in a while.".into(),
            }
        };
        let res = req
            .basic_auth(&self.key, Some(""))
            .header("Stripe-Version", VERSION)
            .send()
            .await
            .map_err(gone)?;
        let status = res.status();
        let body = res.bytes().await.map_err(gone)?;
        if status.is_success() {
            return serde_json::from_slice(&body).map_err(|e| {
                tracing::warn!("Stripe: an answer couldn't be read: {e}");
                Refused {
                    status: status.as_u16(),
                    why: "Stripe answered in a way Rollcall doesn't know.".into(),
                }
            });
        }
        let said = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(|m| clip(m, 400)))
            .map(|m| format!(" It said: {m}"))
            .unwrap_or_default();
        Err(Refused {
            status: status.as_u16(),
            why: match status.as_u16() {
                // Stripe's message has part of the key in it.
                401 => "Stripe refused the key. Make a new one and save it.".into(),
                403 => format!("The Stripe key isn't allowed to do that.{said}"),
                429 => "Stripe asks Rollcall to slow down. Try again in a while.".into(),
                400..500 => format!("Stripe didn't take it.{said}"),
                n => format!("Stripe has a problem of its own ({n}). Try again in a while."),
            },
        })
    }
}

#[derive(Deserialize)]
struct List<T> {
    data: Vec<T>,
}

#[derive(Deserialize)]
struct Made {
    id: String,
    url: String,
}

/// A checkout: one customer paying on a link.
#[derive(Deserialize)]
struct Session {
    id: String,
    payment_status: String,
    amount_total: Option<i64>,
    currency: Option<String>,
    payment_intent: Option<Intent>,
}

#[derive(Deserialize)]
struct Intent {
    status: String,
    latest_charge: Option<Charge>,
}

#[derive(Deserialize)]
struct Charge {
    amount: i64,
    #[serde(default)]
    amount_refunded: i64,
    #[serde(default)]
    disputed: bool,
    created: i64,
    /// What it did to the balance: not there right away for every way of
    /// paying.
    balance_transaction: Option<Balance>,
}

#[derive(Deserialize)]
struct Balance {
    amount: i64,
    fee: i64,
}

impl Session {
    fn charge(&self) -> Option<&Charge> {
        self.payment_intent.as_ref()?.latest_charge.as_ref()
    }

    /// Stripe's fee out of `paid`. The fee can be in the currency Stripe
    /// pays you in, so it's worked out as its share of the payment.
    fn fee(&self, paid: Decimal) -> Option<Decimal> {
        let b = self.charge()?.balance_transaction.as_ref()?;
        share(paid, b.fee, b.amount)
    }
}

/// `part` out of `whole` of an amount, to the cent.
fn share(amount: Decimal, part: i64, whole: i64) -> Option<Decimal> {
    if whole <= 0 || part < 0 {
        return None;
    }
    let share = amount * Decimal::from(part) / Decimal::from(whole);
    Some(
        share
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
            .min(amount),
    )
}

/// How many decimals Stripe counts a currency in. It counts the króna and
/// the Ugandan shilling in hundredths, though neither has any.
fn decimals(currency: &str) -> u32 {
    match currency.to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "JPY" | "KMF" | "KRW" | "MGA" | "PYG" | "RWF" | "VND"
        | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "JOD" | "KWD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

/// An amount the way Stripe counts it, or None when the currency has no such
/// amount.
fn to_minor(amount: Decimal, currency: &str) -> Option<i64> {
    let whole_only = matches!(currency.to_ascii_uppercase().as_str(), "ISK" | "UGX");
    if whole_only && !amount.fract().is_zero() {
        return None;
    }
    let n = amount * Decimal::from(10i64.pow(decimals(currency)));
    n.fract().is_zero().then(|| n.to_i64()).flatten()
}

fn from_minor(n: i64, currency: &str) -> Decimal {
    Decimal::new(n, decimals(currency)).round_dp(2)
}

// -----------------------------------------------------------------------------
// The key
// -----------------------------------------------------------------------------

/// One thing at a time with an account's key, or with an order's links: a
/// link is never made or paid twice.
async fn alone(id: Uuid) -> tokio::sync::OwnedMutexGuard<()> {
    type Locks = HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>;
    static BUSY: LazyLock<Mutex<Locks>> = LazyLock::new(Default::default);
    let lock = {
        let mut all = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|k, l| *k == id || Arc::strong_count(l) > 1);
        all.entry(id).or_default().clone()
    };
    lock.lock_owned().await
}

/// Saves the key, once Stripe takes it.
pub async fn save(pool: &Db, me: Uuid, typed: &str) -> AppResult<StripeStatus> {
    let key = typed.trim();
    let live = if key.starts_with("rk_live_") {
        true
    } else if key.starts_with("rk_test_") {
        false
    } else if key.starts_with("sk_") {
        return Err(bad(
            "That's a secret key, which can do anything in your Stripe account. Make a \
             restricted key instead: it starts with rk_.",
        ));
    } else {
        return Err(bad("A restricted key starts with rk_live_ or rk_test_."));
    };
    if !(20..=300).contains(&key.len())
        || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(bad("That isn't a whole Stripe key. Copy it again."));
    }
    let _one = alone(me).await;
    let client = Client::new(key);
    // What it has to read. Whether it can write shows with the first link.
    for (path, what) in [
        ("payment_links", "Payment Links"),
        ("checkout/sessions", "Checkout Sessions"),
        ("payment_intents", "Payment Intents"),
        ("charges", "Charges"),
        ("balance_transactions", "Balance Transactions"),
    ] {
        let tried: Result<Value, Refused> = client.get(path, &[("limit", "1")]).await;
        tried.map_err(|r| match r.status {
            403 => bad(format!("The key can't read {what}. {}", r.why)),
            _ => bad(r.why),
        })?;
    }
    // The links that are still open need a key of the account they're in.
    if let Some(l) = repo::unfinished(pool, me).await?.first() {
        let found: Result<Value, Refused> = client
            .get(&format!("payment_links/{}", l.link_id), &[])
            .await;
        found.map_err(|r| match r.status {
            404 => bad(
                "That key is of another Stripe account, or is a test key in place of a live \
                 one, and links made with the saved key are still open. Remove the saved key \
                 first, which closes them.",
            ),
            _ => bad(r.why),
        })?;
    }
    repo::save(pool, me, key, live).await?;
    repo::status(pool, me).await
}

/// Closes the open links and forgets the key; `anyway`, even when they can't
/// be closed.
pub async fn remove(pool: &Db, me: Uuid, anyway: bool) -> AppResult<()> {
    let _one = alone(me).await;
    if repo::key(pool, me).await?.is_some() {
        let client = Client::of(pool, me).await?;
        for l in repo::unfinished(pool, me).await? {
            let closed = shut(pool, &client, l.id).await;
            match closed {
                Ok(StripeLinkState::Processing) if !anyway => {
                    return Err(bad(
                        "A payment is on its way on one of your links. It's only recorded while \
                         the key is here.",
                    ));
                }
                Err(e) if !anyway => {
                    return Err(match e {
                        AppError::BadRequest(why) => {
                            bad(format!("An open link couldn't be closed. {why}"))
                        }
                        e => e,
                    });
                }
                Err(e) => tracing::warn!("Stripe: link {} stays open: {e}", l.link_id),
                _ => {}
            }
        }
    }
    repo::delete(pool, me).await
}

// -----------------------------------------------------------------------------
// An order's links
// -----------------------------------------------------------------------------

/// A link for what the order asks for: the open one while it still fits, or
/// a new one.
pub async fn make(pool: &Db, me: Uuid, order: Uuid, asks: Option<StripeAsks>) -> AppResult<Order> {
    let _one = alone(me).await;
    let client = Client::of(pool, me).await?;
    // Yours, before anything is asked about it.
    orders::get(pool, me, order).await?;
    // Paid just now, it isn't asked for again.
    for l in repo::for_order(pool, me, order).await? {
        if matches!(l.state, StripeLinkState::Open | StripeLinkState::Closing) {
            look_at(pool, &client, l.id).await?;
        }
    }
    let _order = alone(order).await;
    let o = orders::get(pool, me, order).await?;
    if o.status == OrderStatus::Cancelled {
        return Err(bad("That order is cancelled."));
    }
    let asks = asks.unwrap_or_else(|| {
        let deposit = repo::due(&o, StripeAsks::Deposit) > Decimal::ZERO;
        if o.status == OrderStatus::Quote && deposit {
            StripeAsks::Deposit
        } else {
            StripeAsks::Balance
        }
    });
    let amount = repo::due(&o, asks);
    if amount <= Decimal::ZERO {
        return Err(bad(match asks {
            StripeAsks::Balance => "There's nothing left to pay on that order.",
            StripeAsks::Deposit => "There's no deposit left to pay on that order.",
        }));
    }
    for l in repo::for_order(pool, me, order).await? {
        match l.state {
            StripeLinkState::Processing => {
                return Err(bad(
                    "A payment on the last link is on its way. It's recorded once the money is in.",
                ));
            }
            StripeLinkState::Open if l.asks == asks && l.fits(&o) => return Ok(o),
            StripeLinkState::Open => {
                shut_now(pool, &client, &l).await?;
                // Paid as it was being closed.
                if repo::link(pool, l.id).await?.is_some_and(|l| {
                    l.state != StripeLinkState::Closed && l.state != StripeLinkState::Closing
                }) {
                    return orders::get(pool, me, order).await;
                }
            }
            _ => {}
        }
    }
    let currency = o.currency.trim().to_ascii_uppercase();
    let Some(minor) = to_minor(amount, &currency) else {
        return Err(bad(format!(
            "Stripe can't take {amount:.2} {currency}: that currency has no such amount."
        )));
    };
    let called = match (o.status, o.invoice_number) {
        (OrderStatus::Quote, _) => format!("Quote #{}", o.number),
        (_, Some(n)) => format!("Invoice {n}"),
        (_, None) => format!("Order #{}", o.number),
    };
    let name = match asks {
        StripeAsks::Balance => called,
        StripeAsks::Deposit => format!("Deposit, {}{}", called[..1].to_lowercase(), &called[1..]),
    };
    let id = new_id();
    let made: Made = client
        .post(
            "payment_links",
            &[
                ("line_items[0][quantity]", "1".into()),
                (
                    "line_items[0][price_data][currency]",
                    currency.to_lowercase(),
                ),
                ("line_items[0][price_data][unit_amount]", minor.to_string()),
                (
                    "line_items[0][price_data][product_data][name]",
                    name.clone(),
                ),
                ("payment_intent_data[description]", name),
                ("restrictions[completed_sessions][limit]", "1".into()),
                (
                    "inactive_message",
                    "This link is closed: it was paid, or the amount has changed. If you still \
                     have something to pay, ask for a new one."
                        .into(),
                ),
                ("metadata[rollcall_link]", id.to_string()),
                ("metadata[order]", o.number.to_string()),
            ],
        )
        .await?;
    // It's put on invoices, so only what a payment page can be.
    if !made.url.starts_with("https://") {
        return Err(bad("Stripe answered in a way Rollcall doesn't know."));
    }
    let at = now();
    repo::add(
        pool,
        &Link {
            id,
            owner_id: me,
            order_id: Some(order),
            link_id: made.id,
            session_id: None,
            url: made.url,
            amount,
            currency,
            asks,
            live: client.key.starts_with("rk_live_"),
            state: StripeLinkState::Open,
            payment_id: None,
            fee_known: false,
            refunded: None,
            disputed: false,
            problem: None,
            created_at: at,
            paid_at: None,
            checked_at: Some(at),
        },
    )
    .await?;
    orders::get(pool, me, order).await
}

/// Closes the order's open link.
pub async fn close(pool: &Db, me: Uuid, order: Uuid) -> AppResult<Order> {
    orders::get(pool, me, order).await?;
    let client = Client::of(pool, me).await?;
    for l in repo::for_order(pool, me, order).await? {
        if matches!(l.state, StripeLinkState::Open | StripeLinkState::Closing) {
            shut(pool, &client, l.id).await?;
        }
    }
    orders::get(pool, me, order).await
}

/// Asks Stripe about all of the order's links now.
pub async fn check_order(pool: &Db, me: Uuid, order: Uuid) -> AppResult<Order> {
    orders::get(pool, me, order).await?;
    let client = Client::of(pool, me).await?;
    for l in repo::for_order(pool, me, order).await? {
        if l.state != StripeLinkState::Closed {
            look_at(pool, &client, l.id).await?;
        }
    }
    orders::get(pool, me, order).await
}

/// Closes a link whatever it asks for. Gives where that left it: paid, when
/// it was just before.
async fn shut(pool: &Db, client: &Client, id: Uuid) -> AppResult<StripeLinkState> {
    let Some(l) = repo::link(pool, id).await? else {
        return Ok(StripeLinkState::Closed);
    };
    let _one = alone(l.order_id.unwrap_or(l.id)).await;
    let Some(l) = repo::link(pool, id).await? else {
        return Ok(StripeLinkState::Closed);
    };
    if matches!(l.state, StripeLinkState::Open | StripeLinkState::Closing) {
        shut_now(pool, client, &l).await?;
    }
    Ok(repo::link(pool, id)
        .await?
        .map_or(StripeLinkState::Closed, |l| l.state))
}

/// The same, with the order's lock already held.
async fn shut_now(pool: &Db, client: &Client, l: &Link) -> AppResult<()> {
    let off: Result<Value, Refused> = client
        .post(
            &format!("payment_links/{}", l.link_id),
            &[("active", "false".into())],
        )
        .await;
    match off {
        Ok(_) => {}
        Err(r) if r.status == 404 => return lost(pool, l).await,
        Err(r) => return Err(r.into()),
    }
    repo::set_state(pool, l.id, StripeLinkState::Closing, None).await?;
    // Someone with the page already open could still pay.
    let open: List<Id> = client
        .get(
            "checkout/sessions",
            &[
                ("payment_link", l.link_id.as_str()),
                ("status", "open"),
                ("limit", "100"),
            ],
        )
        .await?;
    #[derive(Deserialize)]
    struct Id {
        id: String,
    }
    let mut left = false;
    for s in open.data {
        let done: Result<Value, Refused> = client
            .post(&format!("checkout/sessions/{}/expire", s.id), &[])
            .await;
        if let Err(r) = done {
            tracing::warn!("Stripe: a checkout stays open: {}", r.why);
            left = true;
        }
    }
    // Paid meanwhile.
    if let Some(s) = complete(client, l).await? {
        return settled(pool, l, &s).await;
    }
    // A checkout that couldn't be ended does so within a day: it's looked at
    // again until then.
    if !left {
        repo::set_state(pool, l.id, StripeLinkState::Closed, None).await?;
    }
    Ok(())
}

/// Stripe doesn't know the link.
async fn lost(pool: &Db, l: &Link) -> AppResult<()> {
    let why = "Stripe doesn't know this link: it's from another account.";
    repo::set_state(pool, l.id, StripeLinkState::Closed, Some(why)).await
}

/// The checkout the link was paid in, if it was.
async fn complete(client: &Client, l: &Link) -> Result<Option<Session>, Refused> {
    let expand = format!("data.{EXPAND}");
    let found: List<Session> = client
        .get(
            "checkout/sessions",
            &[
                ("payment_link", l.link_id.as_str()),
                ("status", "complete"),
                ("limit", "1"),
                ("expand[]", &expand),
            ],
        )
        .await?;
    Ok(found.data.into_iter().next())
}

/// Asks Stripe about one link and does what follows from the answer. Gives
/// whether anything on its order changed.
async fn look_at(pool: &Db, client: &Client, id: Uuid) -> AppResult<bool> {
    let Some(l) = repo::link(pool, id).await? else {
        return Ok(false);
    };
    let _one = alone(l.order_id.unwrap_or(l.id)).await;
    let Some(l) = repo::link(pool, id).await? else {
        return Ok(false);
    };
    let started = now();
    match (l.state, &l.session_id) {
        (StripeLinkState::Closed, _) => return Ok(false),
        (StripeLinkState::Open | StripeLinkState::Closing, _) => {
            let paid = match complete(client, &l).await {
                Err(r) if r.status == 404 => {
                    lost(pool, &l).await?;
                    return Ok(true);
                }
                other => other?,
            };
            match paid {
                Some(s) => settled(pool, &l, &s).await?,
                None => {
                    let fits = match l.order_id {
                        Some(o) if l.state == StripeLinkState::Open => {
                            l.fits(&orders::get(pool, l.owner_id, o).await?)
                        }
                        _ => false,
                    };
                    if !fits {
                        shut_now(pool, client, &l).await?;
                    }
                }
            }
        }
        (StripeLinkState::Processing | StripeLinkState::Paid, Some(session)) => {
            let s: Session = client
                .get(
                    &format!("checkout/sessions/{session}"),
                    &[("expand[]", EXPAND)],
                )
                .await?;
            settled(pool, &l, &s).await?;
        }
        (StripeLinkState::Processing | StripeLinkState::Paid, None) => {}
    }
    repo::looked(pool, l.id, started).await?;
    let after = repo::link(pool, id).await?;
    Ok(after.is_some_and(|a| {
        (a.state, a.fee_known, a.refunded, a.disputed)
            != (l.state, l.fee_known, l.refunded, l.disputed)
    }))
}

/// What a finished checkout means for its link and order.
async fn settled(pool: &Db, l: &Link, s: &Session) -> AppResult<()> {
    if l.session_id.as_deref() != Some(&s.id) {
        repo::set_session(pool, l.id, &s.id).await?;
    }
    if l.state == StripeLinkState::Paid {
        return after(pool, l, s).await;
    }
    if s.payment_status != "paid" {
        // A bank debit and the like: the money takes days, or never comes.
        let failed = s
            .payment_intent
            .as_ref()
            .is_some_and(|p| ["requires_payment_method", "canceled"].contains(&p.status.as_str()));
        return if failed {
            let why = "The payment didn't go through. Make a new link to ask again.";
            repo::set_state(pool, l.id, StripeLinkState::Closed, Some(why)).await
        } else {
            repo::set_state(pool, l.id, StripeLinkState::Processing, None).await
        };
    }
    let currency = s
        .currency
        .as_deref()
        .unwrap_or(&l.currency)
        .to_ascii_uppercase();
    let amount = s
        .amount_total
        .map_or(l.amount, |n| from_minor(n, &currency));
    let Some(order) = l.order_id else {
        tracing::warn!("Stripe: {amount} {currency} was paid for an order that was deleted");
        return repo::set_state(pool, l.id, StripeLinkState::Closed, None).await;
    };
    let paid_on = s
        .charge()
        .and_then(|c| DateTime::from_timestamp(c.created, 0))
        .unwrap_or_else(now)
        .date_naive();
    let took = StripeTook {
        link: l.id,
        amount,
        currency,
        paid_on,
        fee: s.fee(amount),
        live: l.live,
    };
    orders::stripe_paid(pool, By::stripe(l.owner_id), order, &took).await?;
    Ok(())
}

/// What happened since a payment was recorded: its fee is known, or it was
/// refunded or disputed.
async fn after(pool: &Db, l: &Link, s: &Session) -> AppResult<()> {
    if let Some(c) = s.charge() {
        let refunded = share(l.amount, c.amount_refunded, c.amount).filter(|r| !r.is_zero());
        if refunded != l.refunded || c.disputed != l.disputed {
            repo::set_after(pool, l.id, refunded, c.disputed).await?;
        }
    }
    if l.fee_known {
        return Ok(());
    }
    let (Some(order), Some(payment)) = (l.order_id, l.payment_id) else {
        return Ok(());
    };
    let o = orders::get(pool, l.owner_id, order).await?;
    let Some(p) = o.payments.iter().find(|p| p.id == payment) else {
        return Ok(());
    };
    let Some(fee) = s.fee(p.amount) else {
        return Ok(());
    };
    // One you typed stays, and a voided payment has none.
    if p.fee.is_none() && p.voided_at.is_none() {
        let by = By::stripe(l.owner_id);
        orders::set_payment_fee(pool, by, order, payment, Some(fee)).await?;
    }
    repo::fee_known(pool, l.id).await
}

// -----------------------------------------------------------------------------
// Looking by itself
// -----------------------------------------------------------------------------

/// Whether a link is to be looked at now. A new one often, an old one less
/// and less, and any whose order changed since right away.
fn is_due(l: &Link, order_changed: Option<DateTime<Utc>>, at: DateTime<Utc>) -> bool {
    let Some(last) = l.checked_at else {
        return true;
    };
    let every = match l.state {
        StripeLinkState::Open | StripeLinkState::Closing => {
            if l.state == StripeLinkState::Open && order_changed.is_none_or(|c| c > last) {
                return true;
            }
            ((at - l.created_at) / 100).clamp(Days::minutes(5), Days::hours(3))
        }
        StripeLinkState::Processing => Days::hours(1),
        StripeLinkState::Paid => {
            let new = l.paid_at.is_some_and(|p| at - p < Days::days(7));
            if new && !l.fee_known {
                Days::hours(1)
            } else {
                Days::days(1)
            }
        }
        StripeLinkState::Closed => return false,
    };
    at - last >= every
}

/// Looks at every link that is due.
pub async fn look(pool: &Db, events: &Events) -> AppResult<()> {
    let at = now();
    let mut due: Vec<Link> = Vec::new();
    for (l, changed) in repo::followed(pool, at - Days::days(WATCH_DAYS)).await? {
        if is_due(&l, changed, at) {
            due.push(l);
        }
    }
    let accounts: HashSet<Uuid> = due.iter().map(|l| l.owner_id).collect();
    let due = &due;
    futures_util::stream::iter(accounts)
        .for_each_concurrent(AT_ONCE, |me| async move {
            let links = due.iter().filter(|l| l.owner_id == me);
            if let Err(e) = look_for(pool, events, me, links).await {
                tracing::warn!("Stripe links of {me}: {e}");
            }
        })
        .await;
    Ok(())
}

async fn look_for<'a>(
    pool: &Db,
    events: &Events,
    me: Uuid,
    links: impl Iterator<Item = &'a Link>,
) -> AppResult<()> {
    let client = Client::of(pool, me).await?;
    let (mut changed, mut failed, mut in_a_row) = (false, None, 0);
    for l in links {
        match look_at(pool, &client, l.id).await {
            Ok(c) => {
                changed |= c;
                in_a_row = 0;
            }
            // The others may still go: one link's trouble isn't theirs, but
            // Stripe being away is.
            Err(AppError::BadRequest(why)) => {
                failed = failed.or(Some(why));
                in_a_row += 1;
                if in_a_row == 3 {
                    break;
                }
            }
            Err(e) => {
                tracing::warn!("Stripe link {}: {e}", l.link_id);
            }
        }
    }
    repo::checked(pool, me, failed.as_deref()).await?;
    if changed {
        events.send(Change {
            topic: "orders".into(),
            client: None,
            users: vec![me],
        });
    }
    Ok(())
}

/// Looks at the links on a schedule. Stops with the server.
pub fn spawn(pool: Db, events: &Events) {
    let tell = events.clone();
    events.spawn(async move {
        let start = tokio::time::Instant::now() + Duration::from_secs(45);
        let mut tick = tokio::time::interval_at(start, LOOK_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = look(&pool, &tell).await {
                tracing::warn!("Stripe: couldn't look at the payment links: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn amounts_are_counted_the_way_stripe_does() {
        for (amount, currency, minor) in [
            ("35.00", "USD", 3500),
            ("1500", "JPY", 1500),
            ("5", "ISK", 500),
            ("5.12", "KWD", 5120),
        ] {
            assert_eq!(to_minor(d(amount), currency), Some(minor), "{currency}");
            assert_eq!(from_minor(minor, currency), d(amount), "{currency}");
        }
        assert_eq!(to_minor(d("10.50"), "JPY"), None);
        assert_eq!(to_minor(d("10.50"), "ISK"), None);
    }

    #[test]
    fn a_fee_in_another_currency_is_its_share() {
        // 100.00 USD came in as 92.00 EUR, less 3.00 EUR.
        assert_eq!(share(d("100.00"), 300, 9200), Some(d("3.26")));
        assert_eq!(share(d("35.00"), 132, 3500), Some(d("1.32")));
        assert_eq!(share(d("35.00"), 1, 0), None);
    }

    #[test]
    fn an_old_link_is_asked_about_less_often() {
        let at = now();
        let link = |age: Days, looked: Days, state| Link {
            id: new_id(),
            owner_id: new_id(),
            order_id: Some(new_id()),
            link_id: "plink_1".into(),
            session_id: None,
            url: "https://buy.stripe.com/1".into(),
            amount: d("1"),
            currency: "USD".into(),
            asks: StripeAsks::Balance,
            live: false,
            state,
            payment_id: None,
            fee_known: true,
            refunded: None,
            disputed: false,
            problem: None,
            created_at: at - age,
            paid_at: Some(at - age),
            checked_at: Some(at - looked),
        };
        use StripeLinkState::*;
        let calm = Some(at - Days::days(90));
        let new = link(Days::hours(1), Days::minutes(6), Open);
        assert!(is_due(&new, calm, at));
        let old = link(Days::days(30), Days::minutes(6), Open);
        assert!(!is_due(&old, calm, at));
        assert!(is_due(&old, Some(at), at), "its order changed");
        assert!(is_due(&old, None, at), "its order is gone");
        assert!(is_due(
            &link(Days::days(30), Days::hours(4), Open),
            calm,
            at
        ));
        assert!(!is_due(
            &link(Days::days(9), Days::hours(4), Paid),
            calm,
            at
        ));
        assert!(!is_due(
            &link(Days::days(9), Days::days(4), Closed),
            calm,
            at
        ));
    }
}
