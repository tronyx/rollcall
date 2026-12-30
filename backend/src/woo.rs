//! WooCommerce: the orders of your own online store come into Rollcall by
//! themselves.
//!
//! You save the store's address and a REST API key of it with Read
//! permission in Settings › Shop. Every 15 minutes, and on request, the
//! orders changed since the last read are read: a new one the store has
//! accepted is a new order here, with its customer and addresses, and one
//! paid, completed or cancelled there moves on here. Nothing is ever changed
//! at the store. The key goes only to the saved address, over https, and
//! never along with a redirect.

use crate::{
    channel::{self, Buyer, Place, clip, note_state, some},
    db::{Db, now, q},
    error::{AppError, AppResult},
    events::{Change, Events},
    models::{
        DeliveryMethod, NewOrder, NewOrderLine, NewPayment, Order, OrderStatus, PaymentKind,
        SaveWoo, WooStatus,
    },
    repo::{
        orders::{self, By},
        woo as repo,
    },
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use futures_util::StreamExt;
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use url::Url;
use uuid::Uuid;

/// What orders from WooCommerce say they came from.
pub const SOURCE: &str = "WooCommerce";
/// How often the orders are read.
const SYNC_EVERY: Duration = Duration::from_secs(15 * 60);
/// How far back the first read goes.
const FIRST_DAYS: i64 = 90;
/// Orders a page holds (WooCommerce's most).
const PAGE: usize = 100;
/// The most pages one read goes through.
const MAX_PAGES: usize = 100;
/// The most a page of orders may take up, so an address that isn't a store
/// can't fill the memory.
const MAX_BODY: usize = 20 * 1024 * 1024;
/// How many accounts' stores are read at the same time.
const AT_ONCE: usize = 4;
/// All that's asked of an order: what the store's other plugins keep on one
/// stays there.
const FIELDS: &str = "id,number,status,currency,date_created,date_modified_gmt,date_paid,\
                      date_completed_gmt,discount_total,shipping_total,total,total_tax,\
                      customer_id,customer_note,payment_method_title,billing,shipping,\
                      line_items,fee_lines,shipping_lines";

static HTTP_TOO: AtomicBool = AtomicBool::new(false);

/// Takes stores without https. For tests.
#[doc(hidden)]
pub fn allow_http() {
    HTTP_TOO.store(true, Ordering::Relaxed);
}

fn bad(why: impl Into<String>) -> AppError {
    AppError::BadRequest(why.into())
}

// -----------------------------------------------------------------------------
// The store
// -----------------------------------------------------------------------------

/// The store's address as it's kept: https, with nothing after its path.
fn store_url(typed: &str) -> AppResult<String> {
    let typed = typed.trim();
    let wrong = || bad("the store's address is like https://shop.example.com");
    if typed.is_empty() || typed.len() > 400 {
        return Err(wrong());
    }
    let full = if typed.contains("://") {
        typed.to_string()
    } else {
        format!("https://{typed}")
    };
    let mut url = Url::parse(&full).map_err(|_| wrong())?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err(wrong());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad(
            "the store's address has no user name or password in it",
        ));
    }
    match url.scheme() {
        "https" => {}
        "http" if HTTP_TOO.load(Ordering::Relaxed) => {}
        "http" => {
            return Err(bad(
                "The store's address has to start with https://, so its key and your \
                 customers' details aren't sent in the open.",
            ));
        }
        _ => return Err(wrong()),
    }
    url.set_query(None);
    url.set_fragment(None);
    let url = url.to_string();
    let url = url.trim_end_matches('/');
    let url = url.strip_suffix("/wp-admin").unwrap_or(url);
    Ok(url.trim_end_matches('/').to_string())
}

/// The store in a few letters, the same however its address is written:
/// order and customer numbers are only good within one store.
fn store_id(url: &str) -> String {
    let plain = url.split_once("://").map_or(url, |(_, rest)| rest);
    let plain = plain.strip_prefix("www.").unwrap_or(plain);
    Sha256::digest(plain.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Saves the store and its key, once the store takes them.
pub async fn save(pool: &Db, me: Uuid, input: &SaveWoo) -> AppResult<WooStatus> {
    let url = store_url(&input.store_url)?;
    let typed = |v: &Option<String>, prefix: &str, what: &str| -> AppResult<Option<String>> {
        let Some(v) = some(v) else { return Ok(None) };
        let ok = v.starts_with(prefix)
            && v.len() <= 100
            && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if ok {
            Ok(Some(v))
        } else {
            Err(bad(format!("the consumer {what} starts with {prefix}")))
        }
    };
    let key = typed(&input.consumer_key, "ck_", "key")?;
    let secret = typed(&input.consumer_secret, "cs_", "secret")?;
    let before = repo::get(pool, me).await?;
    // A saved key only ever goes to the store it was typed for.
    let kept = before.as_ref().filter(|b| b.store_url == url);
    let same_key = kept.filter(|b| key.as_ref().is_none_or(|k| *k == b.consumer_key));
    let Some(key) = key.or_else(|| kept.map(|b| b.consumer_key.clone())) else {
        return Err(bad("the store's consumer key is needed too"));
    };
    let fresh = secret.is_some() || same_key.is_none();
    let Some(secret) = secret.or_else(|| same_key.and_then(|b| b.consumer_secret.clone())) else {
        return Err(bad("the key's consumer secret is needed too"));
    };
    let mut store = repo::Stored {
        owner_id: me,
        store_url: url,
        store_name: kept.and_then(|b| b.store_name.clone()),
        consumer_key: key,
        consumer_secret: Some(secret),
        auto_sync: input.auto_sync,
        synced_until: None,
        synced_at: None,
        last_error: None,
    };
    if fresh {
        #[derive(Deserialize)]
        struct Named {
            name: Option<String>,
        }
        let client = Client::new(pool, &store).await?;
        let _: Vec<Value> = client
            .get(
                "/wp-json/wc/v3/orders",
                &[("per_page", "1"), ("_fields", "id")],
            )
            .await
            .map_err(bad)?
            .0;
        // Only shown, so a store that doesn't say it is fine.
        if let Ok((n, _)) = client
            .get::<Named>("/wp-json/", &[("_fields", "name")])
            .await
        {
            store.store_name = some(&n.name).map(|n| clip(&n, 200));
        }
    }
    repo::save(pool, &store, kept.is_none()).await?;
    repo::status(pool, me).await
}

/// Requests to one store. What goes wrong is said in words to show.
struct Client {
    http: reqwest::Client,
    base: String,
    key: String,
    secret: String,
}

impl Client {
    /// Within the reach of the account whose store it is.
    async fn new(pool: &Db, s: &repo::Stored) -> AppResult<Self> {
        let reach = crate::repo::accounts::reach(pool, s.owner_id).await?;
        if reach.refuses_target(&s.store_url).await {
            return Err(bad(format!("Couldn't use that store: {}", reach.why())));
        }
        let http = reach
            .client(
                reqwest::Client::builder()
                    .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
                    .timeout(Duration::from_secs(30))
                    .https_only(!HTTP_TOO.load(Ordering::Relaxed)),
            )
            // The key stays with the address it was typed for.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| AppError::Internal(e.into()))?;
        Ok(Self {
            http,
            base: s.store_url.clone(),
            key: s.consumer_key.clone(),
            secret: s.consumer_secret.clone().unwrap_or_default(),
        })
    }

    /// What the store answers, and how many pages there are if it says.
    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<(T, Option<usize>), String> {
        let gone = |e: reqwest::Error| {
            tracing::warn!("WooCommerce: {}", e.without_url());
            "Couldn't reach your store. Check its address, or try again later.".to_string()
        };
        let mut res = self
            .http
            .get(format!("{}{path}", self.base))
            .query(query)
            .basic_auth(&self.key, Some(&self.secret))
            .send()
            .await
            .map_err(gone)?;
        let status = res.status();
        let pages = res
            .headers()
            .get("x-wp-totalpages")
            .and_then(|v| v.to_str().ok()?.parse().ok());
        if status.is_redirection() {
            let to = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| res.url().join(l.to_str().ok()?).ok())
                .map(|u| clip(&u.origin().ascii_serialization(), 200));
            return Err(match to {
                Some(to) => format!(
                    "Your store sends that address on to another one ({to}). Save the address \
                     it really has."
                ),
                None => "Your store sends that address on to another one.".into(),
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(gone)? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err("Your store's answer is too long.".into());
            }
            body.extend_from_slice(&chunk);
        }
        if status.is_success() {
            return match serde_json::from_slice(&body) {
                Ok(v) => Ok((v, pages)),
                Err(_) => Err("That address didn't answer like a WooCommerce store.".into()),
            };
        }
        /// WordPress's error answer.
        #[derive(Deserialize, Default)]
        struct Said {
            message: Option<String>,
        }
        let said = serde_json::from_slice::<Said>(&body)
            .ok()
            .and_then(|s| some(&s.message))
            .map(|m| format!(" It said: {}", clip(&m, 200)))
            .unwrap_or_default();
        Err(match status.as_u16() {
            401 | 403 => format!(
                "Your store refused the key. It needs Read permission, from someone who can \
                 see orders.{said}"
            ),
            404 => format!(
                "There's no WooCommerce at that address, or the store's permalinks are set to \
                 Plain (WordPress › Settings › Permalinks).{said}"
            ),
            429 => "Your store asks Rollcall to slow down. It tries again later.".into(),
            n => format!("Your store answered {n}.{said}"),
        })
    }
}

// -----------------------------------------------------------------------------
// WooCommerce's orders
// -----------------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
struct Contact {
    first_name: Option<String>,
    last_name: Option<String>,
    company: Option<String>,
    address_1: Option<String>,
    address_2: Option<String>,
    city: Option<String>,
    state: Option<String>,
    postcode: Option<String>,
    country: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

impl Contact {
    fn person(&self) -> Option<String> {
        let name = [some(&self.first_name), some(&self.last_name)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        (!name.is_empty()).then_some(name)
    }

    fn name(&self) -> Option<String> {
        self.person().or_else(|| some(&self.company))
    }

    fn place(&self) -> Place {
        // An address here has no line for a company: it goes with the name.
        let name = match (self.person(), some(&self.company)) {
            (Some(p), Some(c)) => Some(format!("{p}, {c}")),
            (p, c) => p.or(c),
        };
        Place {
            name,
            line1: some(&self.address_1),
            line2: some(&self.address_2),
            city: some(&self.city),
            region: some(&self.state),
            postal_code: some(&self.postcode),
            country: some(&self.country),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Meta {
    display_key: Option<Value>,
    display_value: Option<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Line {
    name: Option<String>,
    product_id: Option<i64>,
    variation_id: Option<i64>,
    /// Some plugins sell by the metre: it isn't always whole.
    quantity: Option<f64>,
    /// Before coupons and tax, whatever the store's prices include.
    subtotal: Option<String>,
    sku: Option<Value>,
    meta_data: Vec<Meta>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Fee {
    name: Option<String>,
    total: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Method {
    method_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Sale {
    id: i64,
    /// What the store shows as its number, which a plugin can change.
    number: Option<String>,
    status: String,
    currency: Option<String>,
    /// In the store's own time, as the next one without `_gmt`.
    date_created: Option<String>,
    date_paid: Option<String>,
    date_modified_gmt: Option<String>,
    date_completed_gmt: Option<String>,
    shipping_total: Option<String>,
    total: Option<String>,
    total_tax: Option<String>,
    customer_id: Option<i64>,
    customer_note: Option<String>,
    payment_method_title: Option<String>,
    billing: Contact,
    shipping: Contact,
    line_items: Vec<Line>,
    fee_lines: Vec<Fee>,
    shipping_lines: Vec<Method>,
}

fn amount(s: &Option<String>) -> Decimal {
    s.as_deref()
        .and_then(|s| s.trim().parse::<Decimal>().ok())
        .unwrap_or_default()
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn time(s: &Option<String>) -> Option<NaiveDateTime> {
    s.as_deref()?.parse().ok()
}

fn day(s: &Option<String>) -> Option<NaiveDate> {
    time(s).map(|t| t.date())
}

fn utc(s: &Option<String>) -> Option<DateTime<Utc>> {
    time(s).map(|t| t.and_utc())
}

/// The text without its HTML tags, which a plugin's options can carry.
fn untagged(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

impl Sale {
    fn cancelled(&self) -> bool {
        matches!(
            self.status.as_str(),
            "cancelled" | "refunded" | "failed" | "trash"
        )
    }

    fn done(&self) -> bool {
        self.status == "completed"
    }

    /// Where the store has it.
    fn state(&self) -> &'static str {
        if self.cancelled() {
            "cancelled"
        } else if self.done() {
            "done"
        } else if day(&self.date_paid).is_some() {
            "paid"
        } else {
            "unpaid"
        }
    }

    /// Whether the store has accepted it: paid, or to be made and paid for
    /// later, such as on delivery. One still waiting for its payment isn't.
    fn accepted(&self) -> bool {
        !self.cancelled()
            && (day(&self.date_paid).is_some()
                || matches!(self.status.as_str(), "processing" | "completed"))
    }

    fn number(&self) -> String {
        some(&self.number)
            .map(|n| clip(&n, 200))
            .unwrap_or_else(|| self.id.to_string())
    }

    fn pickup(&self) -> bool {
        !self.shipping_lines.is_empty()
            && self.shipping_lines.iter().all(|m| {
                matches!(
                    m.method_id.as_deref(),
                    Some("local_pickup" | "pickup_location")
                )
            })
    }

    /// Its items, and the discount that makes them come to what the store
    /// says the order did, to the cent.
    fn items(&self, store: &str) -> (Vec<NewOrderLine>, Decimal) {
        let mut items: Vec<NewOrderLine> = self.line_items.iter().map(|l| item(l, store)).collect();
        for f in &self.fee_lines {
            // One taken off is in the discount.
            if amount(&f.total) > Decimal::ZERO {
                let name = some(&f.name).unwrap_or_else(|| "Fee".into());
                items.push(line(clip(&name, 500), 1, amount(&f.total)));
            }
        }
        let come_to: Decimal = items
            .iter()
            .map(|i| i.unit_price * Decimal::from(i.quantity))
            .sum();
        let over =
            come_to + amount(&self.shipping_total) + amount(&self.total_tax) - amount(&self.total);
        if over < Decimal::ZERO {
            let name = if over > Decimal::new(-5, 2) {
                "Rounding"
            } else {
                "Other charges"
            };
            items.push(line(name.into(), 1, -over));
        }
        (items, over.max(Decimal::ZERO))
    }
}

fn line(description: String, quantity: i32, unit_price: Decimal) -> NewOrderLine {
    NewOrderLine {
        id: None,
        description,
        model_id: None,
        filament_id: None,
        quantity,
        plates: None,
        unit_price,
        notes: None,
        taxable: None,
        sku: None,
        source_item: None,
        product_option_id: None,
        remember_product: None,
    }
}

fn item(l: &Line, store: &str) -> NewOrderLine {
    let mut name = some(&l.name).unwrap_or_else(|| "Item".into());
    let mut options = vec![];
    for m in &l.meta_data {
        let (Some(Value::String(k)), Some(Value::String(v))) = (&m.display_key, &m.display_value)
        else {
            continue;
        };
        let (k, v) = (untagged(k), untagged(v));
        // What starts with _ is a plugin's own, and a variation's name often
        // has its options already.
        let named = name.to_lowercase().contains(&v.to_lowercase());
        if !k.is_empty() && !k.starts_with('_') && !v.is_empty() && !named {
            options.push(format!("{k}: {v}"));
        }
    }
    let subtotal = amount(&l.subtotal).max(Decimal::ZERO);
    let sold = l.quantity.unwrap_or(1.0);
    let quantity = match sold.to_i32() {
        Some(n) if n >= 1 && f64::from(n) == sold => n,
        // Part of one: a single line for all of it.
        _ => {
            name = format!("{sold} × {name}");
            1
        }
    };
    if !options.is_empty() {
        name = format!("{name} ({})", options.join(", "));
    }
    // Rounded up: what that's over goes into the order's discount.
    let price = (subtotal / Decimal::from(quantity))
        .round_dp_with_strategy(2, RoundingStrategy::ToPositiveInfinity);
    let sku = match &l.sku {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    NewOrderLine {
        sku: some(&sku).map(|s| clip(&s, 100)),
        source_item: l
            .product_id
            .filter(|p| *p > 0)
            .map(|p| format!("woo:{store}/{p}/{}", l.variation_id.unwrap_or_default())),
        ..line(clip(&name, 500), quantity, price)
    }
}

// -----------------------------------------------------------------------------
// Reading the orders
// -----------------------------------------------------------------------------

/// One read of an account's store at a time, so an order never comes in
/// twice, and a slow store holds up nobody else's.
async fn alone(me: Uuid) -> tokio::sync::OwnedMutexGuard<()> {
    type Locks = HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>;
    static READING: LazyLock<Mutex<Locks>> = LazyLock::new(Default::default);
    let lock = {
        let mut all = READING.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|id, l| *id == me || Arc::strong_count(l) > 1);
        all.entry(me).or_default().clone()
    };
    lock.lock_owned().await
}

/// Reads the orders changed since the last read: how many it added and
/// moved on.
pub async fn sync(pool: &Db, events: &Events, me: Uuid) -> AppResult<(u32, u32)> {
    let _one = alone(me).await;
    let store = repo::get(pool, me)
        .await?
        .filter(|s| s.consumer_secret.is_some())
        .ok_or_else(|| bad("Save your WooCommerce store and its key first."))?;
    let mut r = Read::default();
    let result = match Client::new(pool, &store).await {
        Ok(client) => read(pool, &client, &store, &mut r).await,
        Err(AppError::BadRequest(why)) => Err(why),
        Err(e) => return Err(e),
    };
    let error = result.as_ref().err().or(r.failed.as_ref());
    // An order that didn't go in is read again next time, and so is all
    // that a failed read didn't get to.
    let until = r.newest.filter(|_| error.is_none());
    repo::synced(pool, &store, until, error.map(String::as_str)).await?;
    if r.added + r.updated > 0 {
        events.send(Change {
            topic: "orders".into(),
            client: None,
            users: vec![me],
        });
    }
    result.map_err(bad)?;
    Ok((r.added, r.updated))
}

#[derive(Default)]
struct Read {
    added: u32,
    updated: u32,
    /// The newest change seen.
    newest: Option<DateTime<Utc>>,
    /// Why the first order that didn't come in didn't.
    failed: Option<String>,
}

async fn read(
    pool: &Db,
    client: &Client,
    store: &repo::Stored,
    out: &mut Read,
) -> Result<(), String> {
    let id = store_id(&store.store_url);
    // A little overlap: what's read again changes nothing.
    let since = store
        .synced_until
        .map(|t| t - chrono::Duration::minutes(5))
        .unwrap_or_else(|| now() - chrono::Duration::days(FIRST_DAYS));
    let after = since.format("%Y-%m-%dT%H:%M:%S").to_string();
    for page in 1..=MAX_PAGES {
        // By id, which never changes: an order changed meanwhile doesn't
        // move the others to another page.
        let (sales, pages): (Vec<Value>, _) = client
            .get(
                "/wp-json/wc/v3/orders",
                &[
                    ("modified_after", after.as_str()),
                    ("dates_are_gmt", "true"),
                    ("orderby", "id"),
                    ("order", "asc"),
                    ("per_page", &PAGE.to_string()),
                    ("page", &page.to_string()),
                    ("_fields", FIELDS),
                ],
            )
            .await?;
        let last = pages.map_or(sales.len() < PAGE, |n| page >= n) || sales.is_empty();
        for v in sales {
            let number = v["number"].as_str().unwrap_or("?").to_string();
            let done = match serde_json::from_value::<Sale>(v) {
                Ok(s) => {
                    out.newest = out.newest.max(utc(&s.date_modified_gmt));
                    apply(pool, store.owner_id, &id, &s).await
                }
                Err(e) => Err(bad(format!("it can't be read ({e})"))),
            };
            match done {
                Ok(Applied::Added) => out.added += 1,
                Ok(Applied::Updated) => out.updated += 1,
                Ok(Applied::Nothing) => {}
                Err(e) => {
                    tracing::warn!("WooCommerce order {number}: {e}");
                    out.failed.get_or_insert_with(|| {
                        format!(
                            "WooCommerce order {} didn't come in: {e}",
                            clip(&number, 50)
                        )
                    });
                }
            }
        }
        if last {
            return Ok(());
        }
    }
    Err(format!(
        "Your store has more than {} orders to read at once.",
        MAX_PAGES * PAGE
    ))
}

enum Applied {
    Added,
    Updated,
    Nothing,
}

async fn apply(pool: &Db, me: Uuid, store: &str, s: &Sale) -> AppResult<Applied> {
    let reference = format!("{store}/{}", s.id);
    #[derive(sqlx::FromRow)]
    struct Existing {
        id: Uuid,
        etsy_state: Option<String>,
    }
    let existing: Option<Existing> = pool
        .opt(
            q("SELECT id, etsy_state FROM orders WHERE owner_id = $1 AND store_ref = $2")
                .bind(me)
                .bind(&reference),
        )
        .await?;
    if let Some(e) = existing {
        if e.etsy_state.as_deref() == Some(s.state()) {
            return Ok(Applied::Nothing);
        }
        let order = orders::get(pool, me, e.id).await?;
        return moved_on(pool, me, order, e.etsy_state.as_deref(), s).await;
    }
    if !s.accepted() {
        return Ok(Applied::Nothing);
    }
    if let Some(order) = here_already(pool, me, s).await? {
        name(pool, me, order.id, &reference).await?;
        return moved_on(pool, me, order, None, s).await;
    }
    add(pool, me, store, &reference, s).await?;
    Ok(Applied::Added)
}

async fn name(pool: &Db, me: Uuid, id: Uuid, reference: &str) -> AppResult<()> {
    pool.run(
        q("UPDATE orders SET store_ref = $3 WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me)
            .bind(reference),
    )
    .await?;
    Ok(())
}

/// The same order brought in another way: from a file, or from this store
/// when it had another address. Its number, total and day all have to be
/// the same, since another store's can have the number.
async fn here_already(pool: &Db, me: Uuid, s: &Sale) -> AppResult<Option<Order>> {
    let Some(on) = day(&s.date_created) else {
        return Ok(None);
    };
    let found: Vec<(Uuid,)> = pool
        .all(
            q("SELECT id FROM orders WHERE owner_id = $1 AND external_ref = $2 AND source = $3")
                .bind(me)
                .bind(s.number())
                .bind(SOURCE),
        )
        .await?;
    for (id,) in found {
        let o = orders::get(pool, me, id).await?;
        // A file can give the day in another time zone.
        if (o.ordered_on - on).num_days().abs() <= 1 && o.total == amount(&s.total) {
            return Ok(Some(o));
        }
    }
    Ok(None)
}

/// An order paid, completed or cancelled at the store moves on here; nothing
/// else on it is changed once it is in, so your own edits stay. It moves on
/// only when the store says something new.
async fn moved_on(
    pool: &Db,
    me: Uuid,
    order: Order,
    known: Option<&str>,
    s: &Sale,
) -> AppResult<Applied> {
    use OrderStatus::*;
    let known = known.unwrap_or(match order.status {
        Cancelled => "cancelled",
        Shipped | Completed => "done",
        _ if order.payments.is_empty() && order.balance > Decimal::ZERO => "unpaid",
        _ => "paid",
    });
    if s.state() == known {
        note_state(pool, me, order.id, known).await?;
        return Ok(Applied::Nothing);
    }
    let by = By::woo(me);
    let mut moved = false;
    // Paid since: unless a payment was typed here meanwhile.
    if let Some(on) = day(&s.date_paid)
        && known == "unpaid"
        && !s.cancelled()
        && order.payments.is_empty()
        && order.balance > Decimal::ZERO
    {
        let paid = NewPayment {
            kind: PaymentKind::Payment,
            amount: order.balance,
            method: some(&s.payment_method_title).map(|m| clip(&m, 100)),
            paid_on: Some(on),
            note: None,
            fee: None,
        };
        orders::add_payment(pool, by, order.id, &paid).await?;
        moved = true;
    }
    let to = if s.cancelled() {
        (order.status != Cancelled).then_some(Cancelled)
    } else if s.done() && !matches!(order.status, Shipped | Completed | Cancelled) {
        Some(match order.delivery_method {
            DeliveryMethod::Ship => Shipped,
            _ => Completed,
        })
    } else {
        None
    };
    if let Some(to) = to {
        orders::set_status(pool, by, order.id, to, Some("On WooCommerce")).await?;
        moved = true;
    }
    // Last, so what failed is tried again.
    note_state(pool, me, order.id, s.state()).await?;
    Ok(if moved {
        Applied::Updated
    } else {
        Applied::Nothing
    })
}

async fn add(pool: &Db, me: Uuid, store: &str, reference: &str, s: &Sale) -> AppResult<()> {
    let customer = channel::customer(
        pool,
        me,
        "woocommerce",
        Buyer {
            // 0 is a guest.
            id: s
                .customer_id
                .filter(|c| *c > 0)
                .map(|c| format!("{store}/{c}")),
            name: s
                .billing
                .name()
                .or_else(|| s.shipping.name())
                .or_else(|| some(&s.billing.email))
                .unwrap_or_else(|| "WooCommerce customer".into()),
            email: some(&s.billing.email),
            phone: some(&s.billing.phone),
        },
    )
    .await?;
    let billing = channel::address(pool, me, customer, SOURCE, s.billing.place()).await?;
    let shipping = channel::address(pool, me, customer, SOURCE, s.shipping.place()).await?;
    let address_id = shipping.or(billing);
    let (mut items, discount) = s.items(store);
    for i in &mut items {
        channel::sell(pool, me, i).await?;
    }
    let pickup = s.pickup();
    let paid_on = day(&s.date_paid);
    let order = orders::create(
        pool,
        By::woo(me),
        &NewOrder {
            customer_id: Some(customer),
            address_id,
            billing_address_id: billing.filter(|b| Some(*b) != address_id),
            status: Some(match (s.done(), pickup) {
                (false, _) => OrderStatus::Confirmed,
                (true, false) => OrderStatus::Shipped,
                (true, true) => OrderStatus::Completed,
            }),
            source: Some(SOURCE.into()),
            external_ref: Some(s.number()),
            currency: some(&s.currency),
            discount,
            shipping: amount(&s.shipping_total),
            tax: Some(amount(&s.total_tax)),
            tax_details: None,
            // The day it was bought, not the day it came in.
            ordered_on: day(&s.date_created),
            due_date: None,
            payment_due_on: None,
            valid_until: None,
            deposit: None,
            delivery_method: Some(if pickup {
                DeliveryMethod::Pickup
            } else {
                DeliveryMethod::Ship
            }),
            paid: paid_on.is_some(),
            paid_on,
            carrier: None,
            tracking: None,
            notes: some(&s.customer_note).map(|m| clip(&m, 5000)),
            invoice_note: None,
            items,
            version: None,
        },
    )
    .await?;
    name(pool, me, order.id, reference).await?;
    if s.done() && !pickup {
        // It shipped when it was completed there, not just now.
        pool.run(
            q("UPDATE orders SET shipped_at = $2 WHERE id = $1")
                .bind(order.id)
                .bind(utc(&s.date_completed_gmt)),
        )
        .await?;
    }
    note_state(pool, me, order.id, s.state()).await
}

/// Reads every account's store on the schedule. Stops with the server.
pub fn spawn(pool: Db, events: &Events) {
    let tell = events.clone();
    events.spawn(async move {
        let start = tokio::time::Instant::now() + Duration::from_secs(90);
        let mut tick = tokio::time::interval_at(start, SYNC_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let accounts = match repo::to_sync(&pool).await {
                Ok(a) => a,
                Err(e) => {
                    tracing::warn!("WooCommerce: couldn't list the stores to read: {e}");
                    continue;
                }
            };
            futures_util::stream::iter(accounts)
                .for_each_concurrent(AT_ONCE, |me| {
                    let (pool, tell) = (&pool, &tell);
                    async move {
                        if let Err(e) = sync(pool, tell, me).await {
                            tracing::warn!("WooCommerce orders of {me}: {e}");
                        }
                    }
                })
                .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_address_is_https_and_tidy() {
        let ok = |s: &str| store_url(s).unwrap();
        assert_eq!(ok(" shop.example.com/ "), "https://shop.example.com");
        assert_eq!(
            ok("https://Example.com/shop/wp-admin/?a=1#b"),
            "https://example.com/shop"
        );
        for wrong in [
            "",
            "http://shop.example.com",
            "ftp://shop.example.com",
            "https://me:pw@shop.example.com",
            "https://",
        ] {
            assert!(store_url(wrong).is_err(), "{wrong}");
        }
        assert_eq!(
            store_id("https://www.example.com"),
            store_id("http://example.com")
        );
        assert_ne!(
            store_id("https://example.com/a"),
            store_id("https://example.com/b")
        );
    }

    #[test]
    fn an_order_comes_to_what_the_store_says() {
        let of = |v: Value| {
            let s: Sale = serde_json::from_value(v).unwrap();
            let (items, discount) = s.items("x");
            let sum: Decimal = items
                .iter()
                .map(|i| i.unit_price * Decimal::from(i.quantity))
                .sum();
            assert_eq!(
                sum + amount(&s.shipping_total) + amount(&s.total_tax) - discount,
                amount(&s.total)
            );
            (items, discount.to_string())
        };
        // Three for 10.00 is 3.34 each, less 2 cents.
        let (i, d) = of(serde_json::json!({
            "total": "10.00",
            "line_items": [{ "name": "Clip", "quantity": 3, "subtotal": "10.00" }],
        }));
        assert_eq!(
            (i[0].quantity, i[0].unit_price.to_string().as_str()),
            (3, "3.34")
        );
        assert_eq!(d, "0.02");
        // A cent over, and a fee taken off.
        let (i, d) = of(serde_json::json!({
            "total": "10.01",
            "line_items": [{ "name": "Clip", "quantity": 1, "subtotal": "10.00" }],
        }));
        assert_eq!((i[1].description.as_str(), d.as_str()), ("Rounding", "0"));
        let (i, d) = of(serde_json::json!({
            "total": "8.00",
            "line_items": [{ "name": "Wire", "quantity": 2.5, "subtotal": "10.00" }],
            "fee_lines": [{ "name": "Club", "total": "-2.00" }],
        }));
        assert_eq!((i.len(), i[0].description.as_str()), (1, "2.5 × Wire"));
        assert_eq!(d, "2.00");
    }
}
