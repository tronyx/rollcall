//! Order, invoice and invoice email settings, and sending an invoice.

use super::*;
use crate::models::EmailKind;

pub async fn settings(pool: &Db, me: Uuid) -> AppResult<OrderSettings> {
    let enabled: Option<bool> = pool
        .scalar_opt(q("SELECT orders_enabled FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(OrderSettings {
        enabled: enabled.unwrap_or(false),
    })
}

pub async fn set_settings(pool: &Db, me: Uuid, input: &OrderSettings) -> AppResult<OrderSettings> {
    pool.run(
        q("UPDATE user_settings SET orders_enabled = $2, updated_at = $3 WHERE user_id = $1")
            .bind(me)
            .bind(input.enabled)
            .bind(now()),
    )
    .await?;
    settings(pool, me).await
}

/// The most a logo's `data:` URL can be.
const MAX_LOGO: usize = 500 * 1024;

pub async fn invoice_settings(pool: &Db, me: Uuid) -> AppResult<InvoiceSettings> {
    Ok(pool
        .opt(
            q("SELECT invoice_business_name AS business_name, \
                        invoice_business_details AS business_details, \
                        invoice_logo AS logo, invoice_note AS note, \
                        invoice_payment_days AS payment_days \
                 FROM user_settings WHERE user_id = $1")
            .bind(me),
        )
        .await?
        .unwrap_or_default())
}

/// A `data:` URL of a picture a browser shows, or an error.
fn logo(v: Option<&str>) -> AppResult<Option<String>> {
    let Some(v) = v.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.len() > MAX_LOGO {
        return Err(AppError::BadRequest(
            "the logo is at most 500 KB; try a smaller picture".into(),
        ));
    }
    let ok = ["png", "jpeg", "webp", "gif"]
        .iter()
        .any(|t| v.starts_with(&format!("data:image/{t};base64,")));
    let body = v.split_once(',').map(|(_, b)| b).unwrap_or_default();
    if !ok
        || body.is_empty()
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    {
        return Err(AppError::BadRequest(
            "the logo is a PNG, JPEG, WebP or GIF picture".into(),
        ));
    }
    Ok(Some(v.to_string()))
}

pub async fn set_invoice_settings(
    pool: &Db,
    me: Uuid,
    input: &InvoiceSettings,
) -> AppResult<InvoiceSettings> {
    let name = text(input.business_name.as_deref(), "the business name", 200)?;
    let details = text(
        input.business_details.as_deref(),
        "the business details",
        1000,
    )?;
    let note = text(input.note.as_deref(), "the invoice note", 2000)?;
    let logo = logo(input.logo.as_deref())?;
    let days = invoice_numbers::payment_days(input.payment_days)?;
    pool.run(
        q(
            "UPDATE user_settings SET invoice_business_name = $2, invoice_business_details = $3, \
             invoice_logo = $4, invoice_note = $5, updated_at = $6, \
             invoice_payment_days = $7 WHERE user_id = $1",
        )
        .bind(me)
        .bind(name)
        .bind(details)
        .bind(logo)
        .bind(note)
        .bind(now())
        .bind(days),
    )
    .await?;
    invoice_settings(pool, me).await
}

/// The most an emailed invoice's PDF can be.
pub(crate) const MAX_PDF: usize = 5 * 1024 * 1024;

/// The most invoice emails a member sends in an hour. Each goes out through
/// the admin's mail account, so a member's mistake (or a stolen token) can't
/// send it more than this.
const MEMBER_EMAILS_PER_HOUR: u32 = 20;

static MEMBER_EMAILS: std::sync::LazyLock<crate::ratelimit::Limiter<Uuid>> =
    std::sync::LazyLock::new(|| {
        crate::ratelimit::Limiter::new(
            MEMBER_EMAILS_PER_HOUR,
            std::time::Duration::from_secs(60 * 60),
        )
    });

pub async fn email_settings(pool: &Db, me: Uuid) -> AppResult<InvoiceEmailSettings> {
    let mut s: InvoiceEmailSettings = pool
        .opt(
            q(
                "SELECT invoice_reply_to AS reply_to, invoice_email_subject AS subject, \
                        invoice_email_message AS message, \
                        invoice_reminder_subject AS reminder_subject, \
                        invoice_reminder_message AS reminder_message, \
                        shipped_email_subject AS shipped_subject, \
                        shipped_email_message AS shipped_message, \
                        pickup_email_subject AS pickup_subject, \
                        pickup_email_message AS pickup_message \
                 FROM user_settings WHERE user_id = $1",
            )
            .bind(me),
        )
        .await?
        .unwrap_or_default();
    let server = crate::repo::notifications::server(pool).await?;
    s.server_ready = crate::mail::ready(&server);
    s.sent_from = server.smtp_from.filter(|f| !f.is_empty());
    Ok(s)
}

pub async fn set_email_settings(
    pool: &Db,
    me: Uuid,
    input: &InvoiceEmailSettings,
) -> AppResult<InvoiceEmailSettings> {
    let reply_to = text(input.reply_to.as_deref(), "the reply-to address", 320)?;
    if let Some(r) = &reply_to {
        crate::mail::address(r, "Replies go to").map_err(AppError::BadRequest)?;
    }
    let told = |v: &Option<String>, what: &str, max: usize| text(v.as_deref(), what, max);
    let subject = text(input.subject.as_deref(), "the subject", 300)?;
    let message = text(input.message.as_deref(), "the message", 5000)?;
    let reminder_subject = text(
        input.reminder_subject.as_deref(),
        "the reminder's subject",
        300,
    )?;
    let reminder_message = text(
        input.reminder_message.as_deref(),
        "the reminder's message",
        5000,
    )?;
    pool.run(
        q(
            "UPDATE user_settings SET invoice_reply_to = $2, invoice_email_subject = $3, \
             invoice_email_message = $4, updated_at = $5, invoice_reminder_subject = $6, \
             invoice_reminder_message = $7, shipped_email_subject = $8, \
             shipped_email_message = $9, pickup_email_subject = $10, \
             pickup_email_message = $11 WHERE user_id = $1",
        )
        .bind(me)
        .bind(reply_to)
        .bind(subject)
        .bind(message)
        .bind(now())
        .bind(reminder_subject)
        .bind(reminder_message)
        .bind(told(
            &input.shipped_subject,
            "the shipped email's subject",
            300,
        )?)
        .bind(told(
            &input.shipped_message,
            "the shipped email's message",
            5000,
        )?)
        .bind(told(
            &input.pickup_subject,
            "the pickup email's subject",
            300,
        )?)
        .bind(told(
            &input.pickup_message,
            "the pickup email's message",
            5000,
        )?),
    )
    .await?;
    email_settings(pool, me).await
}

/// Whether an email of this kind fits the order as it is now, or why not.
fn fits(kind: EmailKind, order: &Order) -> AppResult<()> {
    let bad = |why: &str| Err(AppError::BadRequest(why.into()));
    let live = !matches!(order.status, OrderStatus::Quote | OrderStatus::Cancelled);
    // Etsy tells its buyers itself.
    let etsy = order
        .source
        .as_deref()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("etsy"));
    match kind {
        EmailKind::Invoice => Ok(()),
        EmailKind::Reminder if !(live && order.balance > Decimal::ZERO) => {
            bad("There's nothing left to pay on this order.")
        }
        EmailKind::Reminder => Ok(()),
        _ if etsy => bad("Etsy tells its buyers about their orders itself."),
        EmailKind::Shipped
            if !matches!(order.status, OrderStatus::Shipped | OrderStatus::Completed) =>
        {
            bad("This order hasn't shipped yet.")
        }
        EmailKind::Pickup if order.status != OrderStatus::Pickup => {
            bad("This order isn't ready for pickup.")
        }
        EmailKind::Shipped | EmailKind::Pickup => Ok(()),
    }
}

/// Emails an order's customer its invoice (or quote), or how it's getting
/// on, and notes it in the order's history.
/// It goes out through the admin's mail account, so a member sends only to
/// the order's customer, at most [`MEMBER_EMAILS_PER_HOUR`] an hour, and
/// isn't shown the mail server's details when it fails; an admin may send
/// it anywhere.
pub async fn email(
    pool: &Db,
    uploads: &std::path::Path,
    by: super::By,
    admin: bool,
    id: Uuid,
    input: &EmailInvoice,
) -> AppResult<Order> {
    let me = by.shop;
    if !settings(pool, me).await?.enabled {
        return Err(AppError::NotFound("order"));
    }
    let order = get(pool, me, id).await?;
    fits(input.kind, &order)?;
    let to = crate::mail::address(&input.to, "To").map_err(AppError::BadRequest)?;
    if !admin {
        let saved: Option<String> = match order.customer_id {
            Some(c) => {
                pool.scalar_opt(
                    q("SELECT coalesce(email, '') FROM customers WHERE id = $1 AND owner_id = $2")
                        .bind(c)
                        .bind(me),
                )
                .await?
            }
            None => None,
        };
        let Some(saved) = saved.filter(|e| !e.trim().is_empty()) else {
            return Err(AppError::BadRequest(
                "the order's customer has no email address: add one to the customer first".into(),
            ));
        };
        if !saved.trim().eq_ignore_ascii_case(to.email.as_ref()) {
            return Err(AppError::BadRequest(format!(
                "an email goes to the order's customer, {}: change their address on the \
                 customer to send it somewhere else",
                saved.trim()
            )));
        }
    }
    let subject = text(Some(&input.subject), "the subject", 300)?
        .ok_or_else(|| AppError::BadRequest("give the email a subject".into()))?;
    if input.text.len() > 100 * 1024 {
        return Err(AppError::BadRequest("the email's text is too long".into()));
    }
    let what = if order.status == OrderStatus::Quote {
        "Quote"
    } else {
        "Invoice"
    };
    let mut files = Vec::new();
    if let Some(pdf) = input.pdf.as_deref().filter(|p| !p.is_empty()) {
        let bytes = super::documents::decode_pdf(pdf)?;
        let name: String = input
            .pdf_name
            .as_deref()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | '"'))
            .take(100)
            .collect();
        let name = match name.trim() {
            "" => format!("{what} {}.pdf", order.number),
            n if n.to_lowercase().ends_with(".pdf") => n.to_string(),
            n => format!("{n}.pdf"),
        };
        files.push((name, bytes, "application/pdf".to_string()));
    }
    let server = crate::repo::notifications::server(pool).await?;
    if !crate::mail::ready(&server) {
        return Err(AppError::Unavailable(
            "There's no mail server yet: an admin sets one under Settings › Email.".into(),
        ));
    }
    let brand = invoice_settings(pool, me).await?;
    let mine = email_settings(pool, me).await?;
    if !admin && let Err(wait) = MEMBER_EMAILS.take(me, std::time::Instant::now()) {
        return Err(AppError::TooMany(format!(
            "You've sent {MEMBER_EMAILS_PER_HOUR} emails in the last hour. Try again in {} minutes.",
            wait.as_secs().div_ceil(60).max(1)
        )));
    }
    crate::mail::send(
        &server,
        crate::mail::Mail {
            to: to.to_string(),
            subject,
            text: input.text.clone(),
            reply_to: mine.reply_to,
            from_name: brand.business_name,
            files: files.clone(),
        },
    )
    .await
    .map_err(|e| {
        if e == crate::net::HOSTED_ONLY {
            // Nothing was tried: a hosted Rollcall refused the mail
            // server's address, and says only that.
            AppError::Unavailable(e)
        } else if admin {
            AppError::Unavailable(format!("The email didn't go through: {e}."))
        } else {
            // The reason names the admin's mail server and account.
            tracing::warn!(user = %me, "an invoice email didn't go through: {e}");
            AppError::Unavailable(
                "The email didn't go through. An admin can see why with Send a test email \
                 under Settings › Email."
                    .into(),
            )
        }
    })?;
    let mut tx = pool.begin().await?;
    record_status(
        &mut tx,
        id,
        order.status,
        Some(match input.kind {
            EmailKind::Invoice => format!("{what} emailed to {}", to.email),
            EmailKind::Reminder => format!("Payment reminder emailed to {}", to.email),
            EmailKind::Shipped => format!("Told {} it has shipped", to.email),
            EmailKind::Pickup => format!("Told {} it's ready for pickup", to.email),
        }),
        now(),
    )
    .await?;
    let changes =
        super::history::change("to", serde_json::Value::Null, to.email.to_string().into());
    let action = match input.kind {
        EmailKind::Invoice => "emailed",
        EmailKind::Reminder => "reminded",
        EmailKind::Shipped => "told_shipped",
        EmailKind::Pickup => "told_pickup",
    };
    super::history::record(&mut tx, by, "order", id, Some(id), action, changes).await?;
    tx.commit().await?;
    // A copy of what was sent is kept on the order.
    if let Some((_, pdf, _)) = files.first() {
        super::documents::keep(pool, uploads, by, id, pdf, Some(to.email.as_ref())).await?;
    }
    get(pool, me, id).await
}
