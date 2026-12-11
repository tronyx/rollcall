//! Sending email through the mail server set under Settings › Email: the
//! email notifications, the test email and invoices sent to customers as
//! PDF files.

use crate::repo::notifications::ServerRow;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use std::time::Duration;

/// One email.
#[derive(Debug, Default)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    pub text: String,
    /// Where replies go, when not to the sender.
    pub reply_to: Option<String>,
    /// The name the sender shows as, such as a business's name.
    pub from_name: Option<String>,
    /// Files sent with it: name, bytes and type.
    pub files: Vec<(String, Vec<u8>, String)>,
}

/// Whether a mail server is set.
pub fn ready(server: &ServerRow) -> bool {
    server.smtp_host.as_deref().is_some_and(|h| !h.is_empty())
        && server.smtp_from.as_deref().is_some_and(|f| !f.is_empty())
}

/// An address someone typed, or why it isn't one.
pub fn address(v: &str, what: &str) -> Result<Mailbox, String> {
    v.trim()
        .parse::<Mailbox>()
        .map_err(|_| format!("{what} isn't a valid email address"))
}

/// Builds the email, without sending it.
pub fn build(server: &ServerRow, m: Mail) -> Result<Message, String> {
    let mut from = address(
        server.smtp_from.as_deref().unwrap_or_default(),
        "the Send from address in Settings › Email",
    )?;
    if let Some(name) = m
        .from_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        from = Mailbox::new(Some(name.to_string()), from.email);
    }
    let mut b = Message::builder()
        .from(from)
        .to(address(&m.to, "the To address")?)
        .subject(m.subject);
    if let Some(r) = m.reply_to.as_deref().filter(|r| !r.trim().is_empty()) {
        b = b.reply_to(address(r, "the reply-to address")?);
    }
    if m.files.is_empty() {
        return b.body(m.text).map_err(|e| e.to_string());
    }
    let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(m.text));
    for (name, bytes, kind) in m.files {
        let kind = ContentType::parse(&kind).map_err(|e| e.to_string())?;
        parts = parts.singlepart(Attachment::new(name).body(bytes, kind));
    }
    b.multipart(parts).map_err(|e| e.to_string())
}

/// Sends an email; the error is the reason, in plain words.
pub async fn send(server: &ServerRow, m: Mail) -> Result<(), String> {
    let Some(host) = server.smtp_host.as_deref().filter(|h| !h.is_empty()) else {
        return Err("there's no mail server yet: an admin sets one under Settings › Email".into());
    };
    let mail = build(server, m)?;
    let mut builder = match server.smtp_security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            host,
        )),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(|e| e.to_string())?
    .timeout(Some(Duration::from_secs(30)));
    if let Some(port) = server.smtp_port {
        builder = builder.port(port as u16);
    }
    if let Some(user) = server.smtp_username.as_deref().filter(|u| !u.is_empty()) {
        builder = builder.credentials(Credentials::new(
            user.to_string(),
            server.smtp_password.clone().unwrap_or_default(),
        ));
    }
    builder
        .build()
        .send(mail)
        .await
        .map(|_| ())
        .map_err(|e| format!("the mail server said: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> ServerRow {
        ServerRow {
            smtp_host: Some("mail.example.com".into()),
            smtp_from: Some("rollcall@example.com".into()),
            ..Default::default()
        }
    }

    #[test]
    fn an_invoice_comes_as_a_pdf_with_a_reply_to() {
        let m = build(
            &server(),
            Mail {
                to: "pat@example.com".into(),
                subject: "Invoice #3".into(),
                text: "Thanks".into(),
                reply_to: Some("sam@example.com".into()),
                from_name: Some("Sam's Prints".into()),
                files: vec![(
                    "Invoice 3.pdf".into(),
                    b"%PDF-1.4".to_vec(),
                    "application/pdf".into(),
                )],
            },
        )
        .unwrap();
        let raw = String::from_utf8(m.formatted()).unwrap();
        assert!(
            raw.contains("From: =?utf-8?b?U2FtJ3MgUHJpbnRz?= <rollcall@example.com>"),
            "{raw}"
        );
        assert!(raw.contains("Reply-To: sam@example.com"), "{raw}");
        assert!(raw.contains("multipart/mixed"));
        assert!(raw.contains("Content-Type: application/pdf"), "{raw}");
        assert!(
            raw.contains("attachment; filename=\"Invoice 3.pdf\""),
            "{raw}"
        );
    }

    #[test]
    fn plain_mail_and_bad_addresses() {
        let m = build(
            &server(),
            Mail {
                to: "pat@example.com".into(),
                subject: "Hi".into(),
                text: "Hello".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let raw = String::from_utf8(m.formatted()).unwrap();
        assert!(!raw.contains("multipart"));
        let bad = build(
            &server(),
            Mail {
                to: "not an address".into(),
                ..Default::default()
            },
        );
        assert!(bad.unwrap_err().contains("To address"));
    }
}
