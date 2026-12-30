//! Etsy: the orders of your Etsy shop come into Rollcall by themselves.
//!
//! Each account uses its own Etsy app (a "seller app", which Etsy approves
//! for your own shop): its keystring and shared secret are saved
//! in Settings › Orders, and signing in to Etsy (OAuth 2 with PKCE) gives
//! Rollcall a token that reads the shop's receipts. Every 15 minutes, and on
//! request, the receipts changed since the last read become orders: a new
//! paid receipt is a new order, with its buyer as a customer and their
//! address, and a receipt shipped or cancelled on Etsy moves its order on.
//! Nothing is sent to Etsy but these reads. What Etsy kept of a new order
//! goes on its payment: the card processing fee as Etsy says it, and its
//! other fees by the rates you typed, since Etsy doesn't say them by order.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    events::{Change, Events},
    models::{
        Address, DeliveryMethod, EtsyStatus, NewAddress, NewCustomer, NewOrder, NewOrderLine,
        OrderStatus, TaxCollectedBy,
    },
    repo::{
        etsy as repo,
        orders::{self, By},
    },
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use ring::rand::{SecureRandom, SystemRandom};
use rust_decimal::Decimal;
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, RwLock},
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Etsy's API.
const API: &str = "https://api.etsy.com";
/// Where you sign in to Etsy and allow Rollcall in.
const SIGN_IN: &str = "https://www.etsy.com/oauth/connect";
/// Reading the shop's receipts is all Rollcall asks for.
const SCOPES: &str = "transactions_r";
/// How often the orders are read.
pub const SYNC_EVERY: Duration = Duration::from_secs(15 * 60);
/// How far back the first read goes.
const FIRST_DAYS: i64 = 90;
/// Receipts a page holds (Etsy's most).
const PAGE: usize = 100;
/// The most pages one read goes through.
const MAX_PAGES: usize = 50;
/// How long a sign-in that was started may take.
const PENDING_FOR: Duration = Duration::from_secs(15 * 60);
/// The most orders one read asks the fee of, each a request of its own.
/// Etsy allows an app 10,000 a day; the rest are asked the next time.
const FEES_AT_ONCE: usize = 50;
/// How long the fee of an order Etsy names none for is asked again.
const FEE_DAYS: i64 = 7;
/// What orders from Etsy say they came from.
pub const SOURCE: &str = "Etsy";

/// Other servers in place of Etsy's, for tests: `(api, sign_in)`.
static SERVERS: RwLock<Option<(String, String)>> = RwLock::new(None);

/// Talks to these servers in place of Etsy's. For tests.
#[doc(hidden)]
pub fn use_servers(api: &str, sign_in: &str) {
    *SERVERS.write().unwrap_or_else(|e| e.into_inner()) =
        Some((api.trim_end_matches('/').to_string(), sign_in.to_string()));
}

fn api() -> String {
    SERVERS
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.0.clone()))
        .unwrap_or_else(|| API.to_string())
}

fn sign_in() -> String {
    SERVERS
        .read()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.1.clone()))
        .unwrap_or_else(|| SIGN_IN.to_string())
}

fn http() -> reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("an HTTP client")
    });
    CLIENT.clone()
}

// -----------------------------------------------------------------------------
// Signing in
// -----------------------------------------------------------------------------

/// A sign-in that was started and waits for Etsy to send the browser back.
struct Pending {
    owner: Uuid,
    verifier: String,
    redirect_uri: String,
    at: Instant,
}

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);

fn random(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    SystemRandom::new().fill(&mut buf).expect("random bytes");
    URL_SAFE_NO_PAD.encode(buf)
}

/// Where to send the browser to sign in to Etsy and allow Rollcall in. Etsy
/// sends it back to `redirect_uri` with a code for [`finish`].
pub async fn connect(pool: &Db, me: Uuid, redirect_uri: &str) -> AppResult<String> {
    let Some(app) = repo::get(pool, me).await? else {
        return Err(AppError::BadRequest(
            "Save your Etsy app's keystring and shared secret first.".into(),
        ));
    };
    let redirect_uri = redirect_uri.trim();
    let ok = redirect_uri.len() <= 500
        && url::Url::parse(redirect_uri)
            .is_ok_and(|u| matches!(u.scheme(), "https" | "http") && u.host().is_some());
    if !ok {
        return Err(AppError::BadRequest(
            "the callback URL is the address of Rollcall's Etsy page".into(),
        ));
    }
    // PKCE: the code is only good with the verifier, which stays here.
    let verifier = random(48);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random(24);
    {
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|_, p| p.at.elapsed() < PENDING_FOR);
        pending.insert(
            state.clone(),
            Pending {
                owner: me,
                verifier,
                redirect_uri: redirect_uri.to_string(),
                at: Instant::now(),
            },
        );
    }
    let url = url::Url::parse_with_params(
        &sign_in(),
        [
            ("response_type", "code"),
            ("client_id", app.keystring.as_str()),
            ("redirect_uri", redirect_uri),
            ("scope", SCOPES),
            ("state", state.as_str()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|e| AppError::Internal(e.into()))?;
    Ok(url.to_string())
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
}

#[derive(Deserialize)]
struct Me {
    shop_id: Option<i64>,
}

#[derive(Deserialize)]
struct Shop {
    shop_name: String,
}

/// Takes the code Etsy sent back: Rollcall is signed in to your shop.
pub async fn finish(pool: &Db, me: Uuid, code: &str, state: &str) -> AppResult<EtsyStatus> {
    let pending = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(state)
        .filter(|p| p.owner == me && p.at.elapsed() < PENDING_FOR);
    let Some(pending) = pending else {
        return Err(AppError::BadRequest(
            "That Etsy sign-in has expired or wasn't started here. Connect again.".into(),
        ));
    };
    let Some(app) = repo::get(pool, me).await? else {
        return Err(AppError::NotFound("Etsy app"));
    };
    let tokens = token(
        &api_key(&app),
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &app.keystring),
            ("redirect_uri", &pending.redirect_uri),
            ("code", code.trim()),
            ("code_verifier", &pending.verifier),
        ],
    )
    .await
    .map_err(Fail::into_app)?;
    let expires = now() + chrono::Duration::seconds(tokens.expires_in);
    repo::set_tokens(
        pool,
        me,
        &tokens.access_token,
        &tokens.refresh_token,
        expires,
    )
    .await?;
    let mut client = Client::new(pool, repo::get(pool, me).await?.expect("just saved"));
    let user: Me = client
        .get("/v3/application/users/me")
        .await
        .map_err(Fail::into_app)?;
    let Some(shop_id) = user.shop_id else {
        repo::signed_out(pool, me, Some("That Etsy account has no shop.")).await?;
        return Err(AppError::BadRequest(
            "That Etsy account has no shop.".into(),
        ));
    };
    let shop: Shop = client
        .get(&format!("/v3/application/shops/{shop_id}"))
        .await
        .map_err(Fail::into_app)?;
    repo::set_shop(pool, me, &shop_id.to_string(), &shop.shop_name).await?;
    repo::status(pool, me).await
}

// -----------------------------------------------------------------------------
// Talking to Etsy
// -----------------------------------------------------------------------------

/// Why a request to Etsy failed.
enum Fail {
    /// Etsy no longer takes the sign-in: connect again.
    SignedOut(String),
    /// There's no such thing on Etsy.
    Missing(String),
    Other(String),
}

impl Fail {
    fn message(&self) -> &str {
        match self {
            Self::SignedOut(m) | Self::Missing(m) | Self::Other(m) => m,
        }
    }

    fn into_app(self) -> AppError {
        // Said in the log too: a proxy in front of Rollcall may swap the
        // answer for its own error page, and then this is the only trace.
        tracing::warn!("Etsy: {}", self.message());
        AppError::BadRequest(self.message().to_string())
    }
}

/// Etsy's error answer.
#[derive(Deserialize, Default)]
struct EtsyError {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

async fn said(res: reqwest::Response) -> String {
    let status = res.status();
    let body: EtsyError = res.json().await.unwrap_or_default();
    match body.error_description.or(body.error) {
        Some(m) => format!("Etsy said: {m}"),
        None => format!("Etsy answered {status}"),
    }
}

fn unreachable(e: reqwest::Error) -> Fail {
    tracing::warn!("Etsy: {e}");
    Fail::Other("Couldn't reach Etsy. Try again later.".into())
}

/// Etsy wants `keystring:shared_secret` as the key on every request,
/// getting a token included.
fn api_key(app: &repo::Stored) -> String {
    format!(
        "{}:{}",
        app.keystring,
        app.shared_secret.as_deref().unwrap_or_default()
    )
}

async fn token(api_key: &str, form: &[(&str, &str)]) -> Result<Tokens, Fail> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let res = http()
        .post(format!("{}/v3/public/oauth/token", api()))
        .header("x-api-key", api_key)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(body)
        .send()
        .await
        .map_err(unreachable)?;
    if res.status().is_success() {
        return res.json().await.map_err(unreachable);
    }
    let refused = matches!(res.status().as_u16(), 400 | 401);
    let message = said(res).await;
    Err(if refused {
        Fail::SignedOut(message)
    } else {
        Fail::Other(message)
    })
}

/// Requests to Etsy for one account, keeping its sign-in fresh.
struct Client<'a> {
    pool: &'a Db,
    app: repo::Stored,
}

impl<'a> Client<'a> {
    fn new(pool: &'a Db, app: repo::Stored) -> Self {
        Self { pool, app }
    }

    fn api_key(&self) -> String {
        api_key(&self.app)
    }

    /// A new access token from the refresh token.
    async fn refresh(&mut self) -> Result<(), Fail> {
        let Some(refresh) = self.app.refresh_token.clone() else {
            return Err(Fail::SignedOut("Connect your Etsy shop again.".into()));
        };
        let keystring = self.app.keystring.clone();
        let t = token(
            &self.api_key(),
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &keystring),
                ("refresh_token", &refresh),
            ],
        )
        .await?;
        let expires = now() + chrono::Duration::seconds(t.expires_in);
        repo::set_tokens(
            self.pool,
            self.app.owner_id,
            &t.access_token,
            &t.refresh_token,
            expires,
        )
        .await
        .map_err(|e| Fail::Other(e.to_string()))?;
        self.app.access_token = Some(t.access_token);
        self.app.refresh_token = Some(t.refresh_token);
        self.app.token_expires_at = Some(expires);
        Ok(())
    }

    async fn get<T: DeserializeOwned>(&mut self, path: &str) -> Result<T, Fail> {
        let stale = self
            .app
            .token_expires_at
            .is_none_or(|t| t < now() + chrono::Duration::seconds(60));
        if stale || self.app.access_token.is_none() {
            self.refresh().await?;
        }
        for attempt in 0..2 {
            let res = http()
                .get(format!("{}{path}", api()))
                .header("x-api-key", self.api_key())
                .bearer_auth(self.app.access_token.as_deref().unwrap_or_default())
                .send()
                .await
                .map_err(unreachable)?;
            match res.status().as_u16() {
                200..=299 => return res.json().await.map_err(unreachable),
                // The token ran out early, or was replaced: once more.
                401 if attempt == 0 => self.refresh().await?,
                401 => return Err(Fail::SignedOut(said(res).await)),
                429 => {
                    return Err(Fail::Other(
                        "Etsy asks Rollcall to slow down. It tries again later.".into(),
                    ));
                }
                404 => return Err(Fail::Missing(said(res).await)),
                _ => return Err(Fail::Other(said(res).await)),
            }
        }
        unreachable!("the loop returns")
    }
}

// -----------------------------------------------------------------------------
// Etsy's receipts
// -----------------------------------------------------------------------------

#[derive(Deserialize, Clone, Default)]
struct Money {
    amount: i64,
    divisor: i64,
    currency_code: String,
}

impl Money {
    fn dec(&self) -> Decimal {
        (Decimal::from(self.amount) / Decimal::from(self.divisor.max(1))).round_dp(2)
    }
}

fn dec(m: &Option<Money>) -> Decimal {
    m.as_ref().map(Money::dec).unwrap_or_default()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Variation {
    property_id: Option<i64>,
    formatted_name: Option<String>,
    formatted_value: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Transaction {
    title: String,
    listing_id: Option<i64>,
    quantity: i32,
    price: Money,
    sku: Option<String>,
    variations: Vec<Variation>,
    expected_ship_date: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Shipment {
    carrier_name: Option<String>,
    tracking_code: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Receipt {
    receipt_id: i64,
    buyer_user_id: Option<i64>,
    buyer_email: Option<String>,
    name: Option<String>,
    first_line: Option<String>,
    second_line: Option<String>,
    city: Option<String>,
    state: Option<String>,
    zip: Option<String>,
    country_iso: Option<String>,
    status: String,
    is_paid: bool,
    is_shipped: bool,
    message_from_buyer: Option<String>,
    grandtotal: Option<Money>,
    total_shipping_cost: Option<Money>,
    total_tax_cost: Option<Money>,
    total_vat_cost: Option<Money>,
    discount_amt: Option<Money>,
    gift_wrap_price: Option<Money>,
    created_timestamp: i64,
    updated_timestamp: i64,
    transactions: Vec<Transaction>,
    shipments: Vec<Shipment>,
}

impl Receipt {
    fn cancelled(&self) -> bool {
        matches!(
            self.status.to_ascii_lowercase().as_str(),
            "canceled" | "cancelled" | "fully refunded"
        )
    }

    /// Where Etsy has it: `cancelled`, `shipped` or `paid`.
    fn state(&self) -> &'static str {
        if self.cancelled() {
            "cancelled"
        } else if self.is_shipped {
            "shipped"
        } else {
            "paid"
        }
    }

    fn shipment(&self) -> Option<&Shipment> {
        self.shipments
            .iter()
            .rev()
            .find(|s| s.tracking_code.as_deref().is_some_and(|t| !t.is_empty()))
    }

    fn currency(&self) -> Option<String> {
        self.grandtotal
            .as_ref()
            .or(self.transactions.first().map(|t| &t.price))
            .map(|m| m.currency_code.clone())
            .filter(|c| !c.is_empty())
    }
}

#[derive(Deserialize)]
struct Page<T> {
    results: Vec<T>,
}

fn at(ts: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(ts, 0)
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

fn some(s: &Option<String>) -> Option<String> {
    s.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

// -----------------------------------------------------------------------------
// Reading the orders
// -----------------------------------------------------------------------------

/// One read at a time, so a receipt never becomes two orders.
static SYNCING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

/// Reads the receipts changed since the last read into orders: how many
/// orders it added and moved on.
pub async fn sync(pool: &Db, events: &Events, me: Uuid) -> AppResult<(u32, u32)> {
    let _one = SYNCING.lock().await;
    let app = repo::get(pool, me)
        .await?
        .filter(repo::Stored::connected)
        .ok_or_else(|| AppError::BadRequest("Connect your Etsy shop first.".into()))?;
    let mut client = Client::new(pool, app);
    let result = read(&mut client).await;
    let changed = match &result {
        Ok(r) => {
            let error = r.failed.as_deref().or(r.fees_failed.as_deref());
            repo::synced(pool, me, r.until, error).await?;
            r.added + r.updated + r.fees
        }
        Err(Fail::SignedOut(m)) => {
            let why = format!("Etsy signed Rollcall out ({m}). Connect again.");
            repo::signed_out(pool, me, Some(&why)).await?;
            0
        }
        Err(Fail::Missing(m) | Fail::Other(m)) => {
            repo::synced(pool, me, None, Some(m)).await?;
            0
        }
    };
    if changed > 0 {
        events.send(Change {
            topic: "orders".into(),
            client: None,
            users: vec![me],
        });
    }
    match result {
        Ok(r) => Ok((r.added, r.updated)),
        Err(f) => Err(f.into_app()),
    }
}

struct Read {
    added: u32,
    updated: u32,
    /// The newest change seen, when every receipt went in.
    until: Option<DateTime<Utc>>,
    failed: Option<String>,
    /// How many orders' fees changed, and why the others couldn't be read.
    fees: u32,
    fees_failed: Option<String>,
}

async fn read(client: &mut Client<'_>) -> Result<Read, Fail> {
    let me = client.app.owner_id;
    let shop = client.app.shop_id.clone().unwrap_or_default();
    // A little overlap: a receipt changed in the same second as the last
    // read is read again, which changes nothing.
    let since = client
        .app
        .synced_until
        .map(|t| t - chrono::Duration::minutes(5))
        .unwrap_or_else(|| now() - chrono::Duration::days(FIRST_DAYS));
    let mut out = Read {
        added: 0,
        updated: 0,
        until: None,
        failed: None,
        fees: 0,
        fees_failed: None,
    };
    let rates = Rates {
        pct: client.app.fee_pct.unwrap_or_default(),
        item: client.app.fee_item.unwrap_or_default(),
    };
    let mut newest: Option<DateTime<Utc>> = None;
    for page in 0..MAX_PAGES {
        let path = format!(
            "/v3/application/shops/{shop}/receipts?min_last_modified={}&limit={PAGE}&offset={}\
             &sort_on=updated&sort_order=asc",
            since.timestamp(),
            page * PAGE
        );
        let receipts: Page<Receipt> = client.get(&path).await?;
        let full = receipts.results.len() >= PAGE;
        for r in &receipts.results {
            match apply(client.pool, me, r, rates).await {
                Ok(Applied::Added) => out.added += 1,
                Ok(Applied::Updated) => out.updated += 1,
                Ok(Applied::Nothing) => {}
                Err(e) => {
                    tracing::warn!("Etsy receipt {}: {e}", r.receipt_id);
                    out.failed.get_or_insert_with(|| {
                        format!("Etsy order {} didn't come in: {e}", r.receipt_id)
                    });
                }
            }
            newest = newest.max(at(r.updated_timestamp));
        }
        if !full {
            break;
        }
    }
    // A receipt that didn't go in is read again next time.
    if out.failed.is_none() {
        out.until = newest;
    }
    // The orders are in whether or not their fees can be read.
    match read_fees(client, &shop).await {
        Ok(n) => out.fees = n,
        Err(Fail::SignedOut(m)) => return Err(Fail::SignedOut(m)),
        Err(f) => {
            out.fees_failed = Some(format!(
                "Couldn't read what Etsy kept of your orders, so it's read again later. {}",
                f.message()
            ));
        }
    }
    Ok(out)
}

/// What you typed that Etsy keeps of a sale besides its processing fee.
#[derive(Clone, Copy)]
struct Rates {
    pct: Decimal,
    item: Decimal,
}

impl Rates {
    /// What they come to on a receipt: the percent is of what the buyer paid
    /// for the items, gift wrap and shipping, before tax.
    fn of(&self, r: &Receipt) -> Decimal {
        let items: Decimal = r
            .transactions
            .iter()
            .map(|t| t.price.dec() * Decimal::from(t.quantity.max(1)))
            .sum();
        let count: i64 = r
            .transactions
            .iter()
            .map(|t| i64::from(t.quantity.max(1)))
            .sum();
        let paid =
            items + dec(&r.gift_wrap_price) + dec(&r.total_shipping_cost) - dec(&r.discount_amt);
        orders::cents(
            paid.max(Decimal::ZERO) * self.pct / Decimal::ONE_HUNDRED
                + self.item * Decimal::from(count),
        )
    }
}

/// A payment Etsy took for a receipt.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Payment {
    amount_gross: Option<Money>,
    /// The card processing fee.
    amount_fees: Option<Money>,
    /// The same after a refund.
    adjusted_fees: Option<Money>,
}

/// The processing fee of these payments of an order, in its currency. None
/// when Etsy says none. Your payment account can be in another currency than
/// the order: then it's the same share of the order as it was of the payment.
fn processing(payments: &[Payment], currency: &str, total: Decimal) -> Option<Decimal> {
    let fees: Vec<Decimal> = payments
        .iter()
        .filter_map(|p| {
            let fee = p.adjusted_fees.as_ref().or(p.amount_fees.as_ref())?;
            if fee.currency_code.eq_ignore_ascii_case(currency) {
                return Some(fee.dec());
            }
            let gross = p.amount_gross.as_ref()?;
            let same = gross.currency_code == fee.currency_code && gross.amount > 0;
            same.then(|| orders::cents(total * fee.dec() / gross.dec()))
        })
        .collect();
    (!fees.is_empty()).then(|| fees.iter().sum())
}

/// Puts what Etsy kept on the payments of the orders it isn't known of yet:
/// how many changed. An order Etsy names no payment for, such as one paid
/// another way, gets what your rates come to, and is asked again for a week.
async fn read_fees(client: &mut Client<'_>, shop: &str) -> Result<u32, Fail> {
    #[derive(sqlx::FromRow)]
    struct Waiting {
        id: Uuid,
        external_ref: String,
    }
    let me = client.app.owner_id;
    let failed = |e: AppError| Fail::Other(e.to_string());
    let waiting: Vec<Waiting> = client
        .pool
        .all(
            q(format!(
                "SELECT id, external_ref FROM orders WHERE owner_id = $1 AND source = $2 \
                 AND external_ref IS NOT NULL AND etsy_fee_rest IS NOT NULL AND created_at > $3 \
                 ORDER BY CASE WHEN etsy_fee IS NULL THEN 0 ELSE 1 END, created_at \
                 LIMIT {FEES_AT_ONCE}"
            ))
            .bind(me)
            .bind(SOURCE)
            .bind(now() - chrono::Duration::days(FEE_DAYS)),
        )
        .await
        .map_err(|e| Fail::Other(e.to_string()))?;
    let mut changed = 0;
    for o in waiting {
        // Typed by hand, another one isn't an address.
        let Ok(receipt) = o.external_ref.trim().parse::<i64>() else {
            continue;
        };
        let path = format!("/v3/application/shops/{shop}/receipts/{receipt}/payments");
        let payments: Vec<Payment> = match client.get::<Page<Payment>>(&path).await {
            Ok(p) => p.results,
            Err(Fail::Missing(_)) => vec![],
            Err(f) => return Err(f),
        };
        let order = orders::get(client.pool, me, o.id).await.map_err(failed)?;
        let fee = processing(&payments, &order.currency, order.total);
        if orders::etsy_fee(client.pool, By::etsy(me), o.id, fee)
            .await
            .map_err(failed)?
        {
            changed += 1;
        }
    }
    Ok(changed)
}

enum Applied {
    Added,
    Updated,
    Nothing,
}

async fn apply(pool: &Db, me: Uuid, r: &Receipt, rates: Rates) -> AppResult<Applied> {
    let reference = r.receipt_id.to_string();
    #[derive(sqlx::FromRow)]
    struct Existing {
        id: Uuid,
        status: OrderStatus,
        etsy_state: Option<String>,
    }
    let existing: Option<Existing> = pool
        .opt(
            q("SELECT id, status, etsy_state FROM orders \
               WHERE owner_id = $1 AND external_ref = $2 AND source = $3")
            .bind(me)
            .bind(&reference)
            .bind(SOURCE),
        )
        .await?;
    if let Some(o) = existing {
        return moved_on(pool, me, o.id, o.status, o.etsy_state.as_deref(), r).await;
    }
    if r.cancelled() || !r.is_paid {
        return Ok(Applied::Nothing);
    }
    // An order you deleted stays deleted.
    let deleted: Option<String> = pool
        .scalar_opt(
            q("SELECT receipt_id FROM etsy_deleted_receipts \
               WHERE owner_id = $1 AND receipt_id = $2")
            .bind(me)
            .bind(&reference),
        )
        .await?;
    if deleted.is_some() {
        return Ok(Applied::Nothing);
    }
    add(pool, me, r, rates).await?;
    Ok(Applied::Added)
}

/// Remembers where Etsy had the order when it was last moved on.
async fn note_state(pool: &Db, me: Uuid, id: Uuid, state: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE orders SET etsy_state = $3 WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(state),
    )
    .await?;
    Ok(())
}

/// A receipt shipped or cancelled on Etsy moves its order on; nothing else
/// on an order is changed once it is in, so your own edits stay. It moves
/// on only when Etsy says something new: an order you moved back from
/// Shipped stays where you put it while Etsy still says shipped. Orders
/// from before Rollcall remembered this go by their status.
async fn moved_on(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    status: OrderStatus,
    known: Option<&str>,
    r: &Receipt,
) -> AppResult<Applied> {
    use OrderStatus::*;
    let known = known.unwrap_or(match status {
        Cancelled => "cancelled",
        Shipped | Completed => "shipped",
        _ => "paid",
    });
    let state = r.state();
    if state == known {
        return Ok(Applied::Nothing);
    }
    note_state(pool, me, id, state).await?;
    let to = if r.cancelled() {
        if matches!(status, Cancelled) {
            return Ok(Applied::Nothing);
        }
        Cancelled
    } else if r.is_shipped {
        if !matches!(
            status,
            Quote | Confirmed | Printing | Assembling | Ready | Pickup | Delivery
        ) {
            return Ok(Applied::Nothing);
        }
        // Shipped on Etsy, so it ships, whatever it was set to here: its
        // carrier and tracking number then show.
        let s = r.shipment();
        orders::shipped_elsewhere(
            pool,
            By::etsy(me),
            id,
            s.and_then(|s| some(&s.carrier_name)).map(|c| clip(&c, 100)),
            s.and_then(|s| some(&s.tracking_code))
                .map(|t| clip(&t, 200)),
        )
        .await?;
        Shipped
    } else {
        return Ok(Applied::Nothing);
    };
    orders::set_status(pool, By::etsy(me), id, to, Some("On Etsy")).await?;
    Ok(Applied::Updated)
}

/// The receipt's buyer: the customer an earlier order of theirs made, the
/// one with their email, or a new one.
async fn buyer(pool: &Db, me: Uuid, r: &Receipt) -> AppResult<Uuid> {
    let etsy_id = r.buyer_user_id.map(|b| b.to_string());
    if let Some(b) = &etsy_id {
        let found: Option<Uuid> = pool
            .scalar_opt(
                q(
                    "SELECT customer_id FROM customer_sources WHERE owner_id = $1 \
                     AND source = 'etsy' AND external_id = $2",
                )
                .bind(me)
                .bind(b),
            )
            .await?;
        if let Some(id) = found {
            return Ok(id);
        }
    }
    let name = some(&r.name).unwrap_or_else(|| "Etsy buyer".to_string());
    let email = some(&r.buyer_email).filter(|e| e.contains('@'));
    // Someone already here with their email, and no other Etsy buyer's id,
    // is them: they become this buyer, rather than a second customer.
    if let Some(key) = orders::email_key(email.as_deref()) {
        let found: Option<Uuid> = pool
            .scalar_opt(
                q(
                    "SELECT id FROM customers c WHERE owner_id = $1 AND lower(trim(email)) = $2 \
                     AND NOT EXISTS (SELECT 1 FROM customer_sources s \
                                     WHERE s.customer_id = c.id AND s.source = 'etsy') \
                     ORDER BY created_at LIMIT 1",
                )
                .bind(me)
                .bind(key),
            )
            .await?;
        if let Some(id) = found {
            if let Some(b) = &etsy_id {
                remember(pool, me, id, b).await?;
            }
            return Ok(id);
        }
    }
    let c = orders::create_customer(
        pool,
        me,
        &NewCustomer {
            name: clip(&name, 200),
            email: email.map(|e| clip(&e, 320)),
            phone: None,
            notes: None,
            addresses: vec![],
            kind: None,
            company: None,
            tags: None,
            tax: None,
            payment_days: None,
        },
    )
    .await?;
    if let Some(b) = etsy_id {
        remember(pool, me, c.id, &b).await?;
    }
    Ok(c.id)
}

/// Keeps the Etsy buyer's id on the customer, so their next order finds
/// them.
async fn remember(pool: &Db, me: Uuid, customer: Uuid, buyer: &str) -> AppResult<()> {
    pool.run(
        q(crate::db::insert_ignore(
            pool.backend(),
            "INSERT INTO customer_sources (owner_id, source, external_id, customer_id) \
             VALUES ($1, 'etsy', $2, $3)",
        ))
        .bind(me)
        .bind(buyer)
        .bind(customer),
    )
    .await?;
    Ok(())
}

/// The receipt's address among the customer's, added when it's new. Every
/// line counts, so "Apt 5" is never taken for a saved "Apt 2", and so does
/// who it goes to: Etsy's name on a receipt is its recipient's, which for a
/// gift isn't the buyer's.
async fn address(pool: &Db, me: Uuid, customer: Uuid, r: &Receipt) -> AppResult<Option<Uuid>> {
    let Some(line1) = some(&r.first_line) else {
        return Ok(None);
    };
    let c = orders::customer(pool, me, customer).await?;
    // Kept only when it isn't the customer, as an address's recipient is.
    let recipient = some(&r.name)
        .map(|n| clip(&n, 200))
        .filter(|n| !n.eq_ignore_ascii_case(c.name.trim()));
    let wanted = NewAddress {
        label: String::new(),
        recipient,
        line1: clip(&line1, 200),
        line2: some(&r.second_line).map(|l| clip(&l, 200)),
        city: some(&r.city).map(|l| clip(&l, 100)),
        region: some(&r.state).map(|l| clip(&l, 100)),
        postal_code: some(&r.zip).map(|l| clip(&l, 30)),
        country: some(&r.country_iso).map(|l| clip(&l, 100)),
        country_code: some(&r.country_iso)
            .filter(|c| c.len() == 2 && c.chars().all(|x| x.is_ascii_alphabetic())),
        ..Default::default()
    };
    let same = |a: &Address| {
        let eq = |x: Option<&str>, y: Option<&str>| {
            x.map(str::trim)
                .unwrap_or_default()
                .eq_ignore_ascii_case(y.map(str::trim).unwrap_or_default())
        };
        eq(Some(&a.line1), Some(&wanted.line1))
            && eq(a.line2.as_deref(), wanted.line2.as_deref())
            && eq(a.city.as_deref(), wanted.city.as_deref())
            && eq(a.region.as_deref(), wanted.region.as_deref())
            && eq(a.postal_code.as_deref(), wanted.postal_code.as_deref())
            && eq(a.country.as_deref(), wanted.country.as_deref())
            && eq(a.recipient.as_deref(), wanted.recipient.as_deref())
    };
    if let Some(a) = c.addresses.iter().find(|a| same(a)) {
        return Ok(Some(a.id));
    }
    let label = match c.addresses.len() {
        0 => "Etsy".to_string(),
        n => format!("Etsy {}", n + 1),
    };
    let c = orders::add_address(
        pool,
        me,
        customer,
        &NewAddress {
            label,
            ..wanted.clone()
        },
    )
    .await?;
    Ok(c.addresses.iter().find(|a| same(a)).map(|a| a.id))
}

fn item(t: &Transaction) -> NewOrderLine {
    let options: Vec<String> = t
        .variations
        .iter()
        .filter_map(
            |v| match (some(&v.formatted_name), some(&v.formatted_value)) {
                (Some(n), Some(v)) => Some(format!("{n}: {v}")),
                (None, Some(v)) => Some(v),
                _ => None,
            },
        )
        .collect();
    let title = some(&Some(t.title.clone())).unwrap_or_else(|| "Etsy item".to_string());
    let description = if options.is_empty() {
        title
    } else {
        format!("{title} ({})", options.join(", "))
    };
    NewOrderLine {
        id: None,
        description: clip(&description, 500),
        model_id: None,
        filament_id: None,
        quantity: t.quantity.max(1),
        plates: None,
        unit_price: t.price.dec(),
        notes: None,
        taxable: None,
        sku: some(&t.sku).map(|s| clip(&s, 100)),
        source_item: source_item(t),
        product_option_id: None,
        remember_product: None,
    }
}

/// Sells an item from the shop's product it is, if it's one: how it's
/// printed comes from the product, its name and price stay Etsy's.
async fn sell(pool: &Db, me: Uuid, i: &mut NewOrderLine) -> AppResult<()> {
    let found = orders::sold_as(pool, me, i.source_item.as_deref(), i.sku.as_deref()).await?;
    let Some(p) = found else { return Ok(()) };
    i.product_option_id = Some(Some(p.option_id));
    i.model_id = p.model_id;
    i.filament_id = p.filament_id;
    i.plates = Some(p.plates);
    i.sku = i.sku.take().or(p.sku);
    Ok(())
}

/// Etsy's property for what a buyer typed on a listing that asks for it.
const PERSONALIZATION: i64 = 54;

/// The listing and options a sale was of, the same for each sale of them:
/// "1234|color: blue|size: large". What the buyer typed isn't in it.
fn source_item(t: &Transaction) -> Option<String> {
    let listing = t.listing_id?;
    let mut options: Vec<String> = t
        .variations
        .iter()
        .filter(|v| v.property_id != Some(PERSONALIZATION))
        .filter_map(|v| {
            let value = some(&v.formatted_value)?;
            let name = some(&v.formatted_name).unwrap_or_default();
            Some(format!("{name}: {value}").to_lowercase())
        })
        .collect();
    options.sort();
    let all = std::iter::once(listing.to_string())
        .chain(options)
        .collect::<Vec<_>>()
        .join("|");
    // Cut short, it could be another option's.
    (all.chars().count() <= 500).then_some(all)
}

async fn add(pool: &Db, me: Uuid, r: &Receipt, rates: Rates) -> AppResult<()> {
    let customer = buyer(pool, me, r).await?;
    let address_id = address(pool, me, customer, r).await?;
    let mut items: Vec<NewOrderLine> = r.transactions.iter().map(item).collect();
    for i in &mut items {
        sell(pool, me, i).await?;
    }
    let wrap = dec(&r.gift_wrap_price);
    if wrap > Decimal::ZERO {
        items.push(NewOrderLine {
            id: None,
            description: "Gift wrap".into(),
            model_id: None,
            filament_id: None,
            quantity: 1,
            plates: None,
            unit_price: wrap,
            notes: None,
            taxable: None,
            sku: None,
            source_item: None,
            product_option_id: None,
            remember_product: None,
        });
    }
    let shipment = r.shipment();
    let due_date = r
        .transactions
        .iter()
        .filter_map(|t| t.expected_ship_date.and_then(at))
        .max()
        .map(|d| d.date_naive());
    let order = orders::create(
        pool,
        By::etsy(me),
        &NewOrder {
            customer_id: Some(customer),
            address_id,
            billing_address_id: None,
            status: Some(if r.is_shipped {
                OrderStatus::Shipped
            } else {
                OrderStatus::Confirmed
            }),
            source: Some(SOURCE.into()),
            external_ref: Some(r.receipt_id.to_string()),
            currency: r.currency(),
            discount: dec(&r.discount_amt),
            shipping: dec(&r.total_shipping_cost),
            tax: Some(dec(&r.total_tax_cost) + dec(&r.total_vat_cost)),
            tax_details: None,
            // The day it was bought, not the day it came in.
            ordered_on: at(r.created_timestamp).map(|d| d.date_naive()),
            due_date,
            payment_due_on: None,
            deposit: None,
            delivery_method: Some(DeliveryMethod::Ship),
            // Etsy took the payment.
            paid: true,
            paid_on: at(r.created_timestamp).map(|d| d.date_naive()),
            carrier: shipment
                .and_then(|s| some(&s.carrier_name))
                .map(|c| clip(&c, 100)),
            tracking: shipment
                .and_then(|s| some(&s.tracking_code))
                .map(|t| clip(&t, 200)),
            notes: some(&r.message_from_buyer).map(|m| clip(&m, 5000)),
            invoice_note: None,
            items,
            version: None,
        },
    )
    .await?;
    let by = collected_by(r.country_iso.as_deref(), order.tax);
    if by != TaxCollectedBy::Seller {
        pool.run(
            q("UPDATE orders SET tax_collected_by = $2 WHERE id = $1")
                .bind(order.id)
                .bind(by),
        )
        .await?;
    }
    // Its fee is read once every order is in.
    pool.run(
        q("UPDATE orders SET etsy_fee_rest = $2 WHERE id = $1")
            .bind(order.id)
            .bind(rates.of(r)),
    )
    .await?;
    note_state(pool, me, order.id, r.state()).await
}

/// Who collected an Etsy order's tax: Etsy, for a sale to the US, where it
/// collects the sales tax of every state; not known elsewhere, where it may
/// or may not have; the seller when there was none.
fn collected_by(country: Option<&str>, tax: Decimal) -> TaxCollectedBy {
    if tax <= Decimal::ZERO {
        TaxCollectedBy::Seller
    } else if country.is_some_and(|c| c.trim().eq_ignore_ascii_case("US")) {
        TaxCollectedBy::Marketplace
    } else {
        TaxCollectedBy::Unknown
    }
}

/// Reads every account's orders on the schedule. Stops with the server.
pub fn spawn(pool: Db, events: &Events) {
    let tell = events.clone();
    events.spawn(async move {
        let start = tokio::time::Instant::now() + Duration::from_secs(60);
        let mut tick = tokio::time::interval_at(start, SYNC_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let accounts = match repo::to_sync(&pool).await {
                Ok(a) => a,
                Err(e) => {
                    tracing::warn!("Etsy: couldn't list the shops to read: {e}");
                    continue;
                }
            };
            for a in accounts {
                if let Err(e) = sync(&pool, &tell, a.owner_id).await {
                    tracing::warn!("Etsy orders of {}: {e}", a.owner_id);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fee_in_another_currency_is_its_share_of_the_order() {
        let money = |amount, currency: &str| {
            Some(Money {
                amount,
                divisor: 100,
                currency_code: currency.into(),
            })
        };
        let total = Decimal::new(3449, 2);
        let of = |p: Payment| processing(&[p], "USD", total);
        assert_eq!(processing(&[], "USD", total), None);
        assert_eq!(of(Payment::default()), None);
        let euros = |adjusted_fees| Payment {
            amount_gross: money(3000, "EUR"),
            amount_fees: money(120, "EUR"),
            adjusted_fees,
        };
        // 4% of 34.49.
        assert_eq!(of(euros(None)), Some(Decimal::new(138, 2)));
        // Part of it back after a refund.
        assert_eq!(of(euros(money(60, "USD"))), Some(Decimal::new(60, 2)));
    }

    #[test]
    fn etsy_collects_the_tax_on_us_sales() {
        let tax = Decimal::new(249, 2);
        assert_eq!(collected_by(Some("US"), tax), TaxCollectedBy::Marketplace);
        assert_eq!(collected_by(Some("us "), tax), TaxCollectedBy::Marketplace);
        // Elsewhere it may or may not have.
        assert_eq!(collected_by(Some("GB"), tax), TaxCollectedBy::Unknown);
        assert_eq!(collected_by(None, tax), TaxCollectedBy::Unknown);
        // With no tax, there was none to collect.
        assert_eq!(
            collected_by(Some("US"), Decimal::ZERO),
            TaxCollectedBy::Seller
        );
    }
}
