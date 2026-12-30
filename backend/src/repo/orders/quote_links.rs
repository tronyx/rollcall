//! The link a shop sends a customer to look at their quote and accept it.
//! Anyone with the link can open it, so:
//!
//! - it's 32 random bytes, kept only as their SHA-256, and not in backups;
//! - it's off until an admin turns it on, ends with the quote, and can be
//!   cancelled; making a new one cancels the last;
//! - it shows only what the quote's PDF says ([`shown`]);
//! - what's accepted is what was sent: the link keeps what the quote said
//!   and its PDF, and can't be accepted once the order says something else.
//!
//! Accepting confirms nothing: the shop is told, and confirms the order.

use super::{By, documents, history, lock_order};
use crate::{
    auth::{hash_secret, new_secret},
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{
        CustomerQuote, CustomerQuoteItem, CustomerQuoteView, NewQuoteLink, Order, OrderStatus,
        QuoteLink, QuoteLinkState,
    },
};
use chrono::{DateTime, Duration, NaiveTime, Utc};
use serde_json::json;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// How long a link to a quote without a last day of its own works, and how
/// long an accepted one still shows what was accepted.
const DAYS: i64 = 30;

/// The longest a link works, however late the quote's last day.
const MAX_DAYS: i64 = 365;

/// The most a customer's name can be.
const MAX_NAME: usize = 100;

#[derive(sqlx::FromRow)]
struct Link {
    id: Uuid,
    order_id: Uuid,
    owner_id: Uuid,
    document_id: Option<Uuid>,
    shown: String,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    accepted_at: Option<DateTime<Utc>>,
    accepted_name: Option<String>,
}

const LINKS: &str = "SELECT l.id, l.order_id, o.owner_id, l.document_id, l.shown, l.created_at, \
                     l.expires_at, l.accepted_at, l.accepted_name \
                     FROM quote_links l JOIN orders o ON o.id = l.order_id";

/// Whether an admin turned the links on.
pub async fn quote_links_on(pool: &Db) -> AppResult<bool> {
    Ok(pool
        .scalar(q("SELECT customer_links FROM app_settings"))
        .await?)
}

pub async fn set_quote_links(pool: &Db, on: bool) -> AppResult<()> {
    pool.run(
        q("UPDATE app_settings SET customer_links = $1, updated_at = $2")
            .bind(on)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// What a link keeps of the quote it was made for.
#[derive(serde::Serialize, serde::Deserialize)]
struct Shown {
    quote: CustomerQuote,
    /// The order's own note. Without one the quote carries the shop's usual
    /// note, and changing that doesn't change the quotes sent already.
    own_note: Option<String>,
    /// The shop's name and details, as on the PDF.
    business_name: Option<String>,
    business_details: Option<String>,
    /// What else the PDF says about the order: [`rest`].
    #[serde(default)]
    rest: serde_json::Value,
}

/// Who and where the quote is for, which is on its PDF but not in what the
/// link shows. What's paid and how to pay may change while a quote is open.
fn rest(o: &Order) -> serde_json::Value {
    let c = &o.customer_details;
    json!({
        "company": c.company, "address": c.address, "billing": c.billing,
        "delivery_method": o.delivery_method, "source": o.source,
        "external_ref": o.external_ref,
    })
}

/// A name someone typed to accept a quote, or why not. It's shown to the
/// shop and in its notifications, where some channels read markup, so it has
/// no character that hides, turns text around, or makes a link or a ping.
fn typed_name(raw: &str) -> AppResult<String> {
    let bad = |why: &str| Err(AppError::BadRequest(why.into()));
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(name) = super::text(Some(&name), "your name", MAX_NAME)? else {
        return bad("Type your name to accept the quote.");
    };
    // The marks that set or turn the direction text is read in.
    let turns = |c: char| {
        matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}')
    };
    if name
        .chars()
        .any(|c| c.is_control() || turns(c) || "<>[]{}|\\`*_~#@/".contains(c))
    {
        return bad("Type just your name, without symbols such as < or @.");
    }
    if !name.chars().any(char::is_alphanumeric) {
        return bad("Type your name to accept the quote.");
    }
    Ok(name)
}

/// What an order's customer sees of it. Costs, notes, prints and who else
/// is involved stay out: each field here is one its PDF has.
fn shown(o: &Order) -> CustomerQuote {
    CustomerQuote {
        number: o.number,
        customer_name: o.customer_name.clone(),
        currency: o.currency.clone(),
        ordered_on: o.ordered_on,
        valid_until: o.valid_until,
        items: o
            .items
            .iter()
            .map(|i| CustomerQuoteItem {
                description: i.description.clone(),
                filament: i.filament_name.clone(),
                quantity: i.quantity,
                unit_price: i.unit_price,
            })
            .collect(),
        subtotal: o.subtotal,
        discount: o.discount,
        shipping: o.shipping,
        tax: o.tax,
        tax_included: o.tax_included,
        total: o.total,
        deposit: o.deposit.as_ref().map(|d| d.amount),
        note: o.invoice_note.clone(),
    }
}

impl Link {
    /// What the quote said when the link was made.
    fn shown(&self) -> AppResult<Shown> {
        serde_json::from_str(&self.shown).map_err(|e| AppError::Internal(e.into()))
    }

    fn changed(&self, o: &Order) -> AppResult<bool> {
        let then = self.shown()?;
        let mut now = shown(o);
        if o.invoice_note == then.own_note {
            now.note.clone_from(&then.quote.note);
        }
        Ok(now != then.quote || o.invoice_note != then.own_note || rest(o) != then.rest)
    }

    fn state(&self, o: &Order, at: DateTime<Utc>) -> AppResult<QuoteLinkState> {
        if let Some(accepted) = self.accepted_at {
            // It shows what was accepted for a while, then ends.
            let until = self.expires_at.max(accepted + Duration::days(DAYS));
            return Ok(if at < until {
                QuoteLinkState::Accepted
            } else {
                QuoteLinkState::Expired
            });
        }
        Ok(
            if o.status != OrderStatus::Quote || o.archived_at.is_some() {
                QuoteLinkState::Closed
            } else if at >= self.expires_at {
                QuoteLinkState::Expired
            } else if self.changed(o)? {
                QuoteLinkState::Changed
            } else {
                QuoteLinkState::Open
            },
        )
    }
}

/// The last link made for an order and not cancelled, as the shop sees it:
/// one that still opens, or was accepted.
pub(super) async fn of_order(pool: &Db, order: &Order) -> AppResult<Option<QuoteLink>> {
    let link: Option<Link> = pool
        .opt(
            q(format!(
                "{LINKS} WHERE l.order_id = $1 AND l.cancelled_at IS NULL \
                 AND (l.token_hash IS NOT NULL OR l.accepted_at IS NOT NULL) \
                 ORDER BY l.created_at DESC, l.id DESC LIMIT 1"
            ))
            .bind(order.id),
        )
        .await?;
    let Some(l) = link else { return Ok(None) };
    let state = match l.accepted_at {
        // For the shop, accepted stays accepted.
        Some(_) => QuoteLinkState::Accepted,
        None => l.state(order, now())?,
    };
    Ok(Some(QuoteLink {
        state,
        created_at: l.created_at,
        expires_at: l.expires_at,
        accepted_at: l.accepted_at,
        changed: l.changed(order)?,
        accepted_name: l.accepted_name,
        document_id: l.document_id,
    }))
}

/// Makes a link to a quote for its customer, in place of the one it had, and
/// gives its secret, which isn't kept.
pub async fn make_quote_link(
    pool: &Db,
    uploads: &Path,
    by: By,
    order: Uuid,
    input: &NewQuoteLink,
) -> AppResult<String> {
    let bad = |why: &str| Err(AppError::BadRequest(why.into()));
    let o = super::get(pool, by.shop, order).await?;
    if !quote_links_on(pool).await? {
        return bad("Links for customers are off: an admin turns them on in the settings.");
    }
    if o.status != OrderStatus::Quote || o.archived_at.is_some() {
        return bad("Only an open quote has a link for its customer.");
    }
    if o.items.is_empty() {
        return bad("The quote has no items yet.");
    }
    let at = now();
    let expires_at = match o.valid_until {
        // Until that day is over everywhere.
        Some(day) => (day + Duration::days(1))
            .and_time(NaiveTime::from_hms_opt(12, 0, 0).expect("noon"))
            .and_utc()
            .min(at + Duration::days(MAX_DAYS)),
        None => at + Duration::days(DAYS),
    };
    if expires_at <= at {
        return bad("The quote's last day has passed: give it a later one first.");
    }
    let pdf = documents::decode_pdf(&input.pdf)?;
    let mut quote = shown(&o);
    let brand = super::invoice_settings(pool, by.shop).await?;
    if quote.note.is_none() {
        quote.note = brand.note;
    }
    let shown = serde_json::to_string(&Shown {
        quote,
        own_note: o.invoice_note.clone(),
        business_name: brand.business_name,
        business_details: brand.business_details,
        rest: rest(&o),
    })
    .map_err(|e| AppError::Internal(e.into()))?;
    let (document, path) = documents::write(uploads, &pdf).await?;
    let token = new_secret();
    let kept = async {
        let mut tx = pool.begin().await?;
        lock_order(&mut tx, by.shop, order).await?;
        // `o` and the PDF are both from the version asked for: the lock
        // just moved it on by one.
        let version: i32 = tx
            .scalar(q("SELECT version FROM orders WHERE id = $1").bind(order))
            .await?;
        if o.version != input.version || version != input.version + 1 {
            return Err(changed());
        }
        cancel(&mut tx, order, at).await?;
        documents::insert(&mut tx, by, order, document, pdf.len(), None).await?;
        let id = Uuid::now_v7();
        tx.run(
            q(
                "INSERT INTO quote_links (id, order_id, token_hash, document_id, shown, \
                 created_at, expires_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(id)
            .bind(order)
            .bind(hash_secret(&token))
            .bind(document)
            .bind(shown)
            .bind(at)
            .bind(expires_at),
        )
        .await?;
        let changes = history::change("expires_at", json!(null), json!(expires_at));
        history::record(
            &mut tx,
            by,
            "quote_link",
            id,
            Some(order),
            "created",
            changes,
        )
        .await?;
        tx.commit().await?;
        AppResult::Ok(())
    }
    .await;
    if let Err(e) = kept {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(e);
    }
    Ok(token)
}

fn changed() -> AppError {
    AppError::Conflict(
        "This order changed after you opened it. Reload it to see the changes, then try again."
            .into(),
    )
}

/// Ends an order's links that weren't accepted. How many there were.
async fn cancel(tx: &mut crate::db::Tx, order: Uuid, at: DateTime<Utc>) -> AppResult<u64> {
    // An accepted one stays, as the record of it, but no longer opens.
    tx.run(
        q(
            "UPDATE quote_links SET token_hash = NULL WHERE order_id = $1 \
           AND accepted_at IS NOT NULL",
        )
        .bind(order),
    )
    .await?;
    Ok(tx
        .run(
            q(
                "UPDATE quote_links SET token_hash = NULL, cancelled_at = $2 \
                 WHERE order_id = $1 AND cancelled_at IS NULL AND accepted_at IS NULL",
            )
            .bind(order)
            .bind(at),
        )
        .await?)
}

/// Cancels an order's link: nobody can open it any more.
pub async fn cancel_quote_link(pool: &Db, by: By, order: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, by.shop, order).await?;
    if cancel(&mut tx, order, now()).await? > 0 {
        history::record(
            &mut tx,
            by,
            "quote_link",
            order,
            Some(order),
            "cancelled",
            Default::default(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The link a secret opens, with its order as it is now. One answer for a
/// link that never was, one cancelled, and links turned off.
async fn find(pool: &Db, token: &str) -> AppResult<(Link, Order)> {
    let gone = || AppError::NotFound("quote");
    // 32 bytes in hex: nothing else is worth a look.
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(gone());
    }
    if !quote_links_on(pool).await? {
        return Err(gone());
    }
    let link: Link = pool
        .opt(
            q(format!(
                "{LINKS} WHERE l.token_hash = $1 AND l.cancelled_at IS NULL"
            ))
            .bind(hash_secret(token)),
        )
        .await?
        .ok_or_else(gone)?;
    if !super::settings(pool, link.owner_id).await?.enabled {
        return Err(gone());
    }
    let order = super::get(pool, link.owner_id, link.order_id).await?;
    Ok((link, order))
}

/// What a customer's link shows them.
pub async fn customer_quote(pool: &Db, token: &str) -> AppResult<CustomerQuoteView> {
    let (link, order) = find(pool, token).await?;
    let state = link.state(&order, now())?;
    let logo = super::invoice_settings(pool, link.owner_id).await?.logo;
    let then = link.shown()?;
    let open = matches!(state, QuoteLinkState::Open | QuoteLinkState::Accepted);
    Ok(CustomerQuoteView {
        state,
        business_name: then.business_name,
        business_details: then.business_details.filter(|_| open),
        logo: logo.filter(|_| open),
        quote: open.then_some(then.quote),
        has_pdf: open && link.document_id.is_some(),
        accepted_at: link.accepted_at.filter(|_| open),
        accepted_name: link.accepted_name.filter(|_| open),
    })
}

/// Where the PDF a customer's link shows is, and its name.
pub async fn customer_quote_pdf(
    pool: &Db,
    uploads: &Path,
    token: &str,
) -> AppResult<(PathBuf, String)> {
    let (link, order) = find(pool, token).await?;
    let open = matches!(
        link.state(&order, now())?,
        QuoteLinkState::Open | QuoteLinkState::Accepted
    );
    let Some(document) = link.document_id.filter(|_| open) else {
        return Err(AppError::NotFound("quote"));
    };
    documents::file(pool, uploads, link.owner_id, link.order_id, document).await
}

/// A customer accepts their quote. Accepting it again changes nothing. Gives
/// the shop it's from, when it was accepted just now.
pub async fn accept_quote(pool: &Db, token: &str, name: &str) -> AppResult<Option<Uuid>> {
    let name = typed_name(name)?;
    let (link, order) = find(pool, token).await?;
    let at = now();
    match link.state(&order, at)? {
        QuoteLinkState::Open => {}
        QuoteLinkState::Accepted => return Ok(None),
        _ => {
            return Err(AppError::Conflict(
                "This quote can't be accepted any more. Ask for a new link.".into(),
            ));
        }
    }
    let mut tx = pool.begin().await?;
    lock_order(&mut tx, link.owner_id, link.order_id).await?;
    let version: i32 = tx
        .scalar(q("SELECT version FROM orders WHERE id = $1").bind(link.order_id))
        .await?;
    // Changed, cancelled or accepted since it was read above.
    if version != order.version + 1 {
        return Err(AppError::Conflict(
            "The quote changed just now. Look at it again, then accept it.".into(),
        ));
    }
    let n = tx
        .run(
            q(
                "UPDATE quote_links SET accepted_at = $2, accepted_name = $3 \
                 WHERE id = $1 AND accepted_at IS NULL AND cancelled_at IS NULL",
            )
            .bind(link.id)
            .bind(at)
            .bind(&name),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("quote"));
    }
    history::record(
        &mut tx,
        By::customer(link.owner_id),
        "quote_link",
        link.id,
        Some(link.order_id),
        "accepted",
        history::change("name", json!(null), json!(name)),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(link.owner_id))
}
