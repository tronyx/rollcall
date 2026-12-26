//! Sending email through the mail server set under Settings › Email: the
//! email notifications, the test email and invoices sent to customers as
//! PDF files.

use crate::net::Reach;
use crate::repo::notifications::ServerRow;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType},
    transport::smtp::{
        SUBMISSION_PORT, SUBMISSIONS_PORT,
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
};
use std::{net::IpAddr, time::Duration};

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

/// An address someone typed, or why it isn't one. Takes `name@example.com`
/// or `Your Shop <name@example.com>`, where the name may have commas or
/// quotes in it (such as `Shop, LLC`), which email needs quoted.
pub fn address(v: &str, what: &str) -> Result<Mailbox, String> {
    let v = v.trim();
    let wrong = || {
        format!(
            "{what} needs an email address, like orders@example.com, or a name and an \
             address, like Your Shop <orders@example.com>"
        )
    };
    let (name, addr) = match v.rsplit_once('<') {
        Some((name, rest)) => (
            Some(name.trim().trim_matches('"').trim()),
            rest.strip_suffix('>').ok_or_else(wrong)?.trim(),
        ),
        None => (None, v),
    };
    let addr: lettre::Address = addr.parse().map_err(|_| wrong())?;
    let name = name.filter(|n| !n.is_empty()).map(str::to_string);
    if name
        .as_deref()
        .is_some_and(|n| n.chars().any(|c| c.is_control() || matches!(c, '<' | '>')))
    {
        return Err(format!(
            "{what} has a name with < or > in it: take them out"
        ));
    }
    Ok(Mailbox::new(name, addr))
}

/// What went wrong talking to the mail server, in plain words.
pub fn explain(e: &lettre::transport::smtp::Error, server: &ServerRow) -> String {
    let host = server.smtp_host.as_deref().unwrap_or_default();
    let port = server
        .smtp_port
        .map(|p| format!(" port {p}"))
        .unwrap_or_default();
    // The server's own words, after lettre's "permanent error (535): ".
    let said = {
        use std::error::Error;
        e.source().map(|s| s.to_string()).unwrap_or_default()
    };
    let lower = format!("{e}").to_lowercase();
    if let Some(code) = e.status() {
        let code = code.to_string();
        let words = if said.is_empty() {
            String::new()
        } else {
            format!(" It said: \"{}\"", said.trim())
        };
        return match code.as_str() {
            "530" | "534" | "535" | "454" if lower.contains("auth") || code != "454" => format!(
                "the mail server turned down the username or password. Fastmail, Gmail and \
                 iCloud need an app password here, not the one you sign in with.{words}"
            ),
            "550" | "551" | "553" | "554" | "501"
                if lower.contains("sender")
                    || lower.contains("from")
                    || lower.contains("not owned")
                    || lower.contains("not allowed") =>
            {
                format!(
                    "the mail server won't send from {}. Use an address or alias that belongs \
                     to the account it signs in with.{words}",
                    server.smtp_from.as_deref().unwrap_or_default()
                )
            }
            c if c.starts_with('4') => {
                format!("the mail server can't take it right now; try again later.{words}")
            }
            _ => format!("the mail server refused it (code {code}).{words}"),
        };
    }
    if e.is_timeout() {
        return format!(
            "{host}{port} didn't answer within 30 seconds. Check the host and port: 587 with \
             STARTTLS, or 465 with TLS"
        );
    }
    if lower.contains("starttls is not supported") {
        return format!(
            "{host}{port} doesn't offer STARTTLS. Port 465 usually needs TLS instead, and a \
             relay on your own network may need None"
        );
    }
    if e.is_tls() || lower.contains("certificate") || lower.contains("handshake") {
        return format!(
            "the secure connection to {host}{port} failed ({}). Check Security: port 587 \
             usually takes STARTTLS and port 465 TLS",
            said.trim()
        );
    }
    if lower.contains("lookup address") || lower.contains("name or service not known") {
        return format!("there's no mail server called {host}; check the host name");
    }
    if lower.contains("refused") {
        return format!("{host}{port} refused the connection; check the host and port");
    }
    format!("the mail server said: {e}")
}

/// Builds the email, without sending it.
pub fn build(server: &ServerRow, m: Mail) -> Result<Message, String> {
    let mut from = address(
        server.smtp_from.as_deref().unwrap_or_default(),
        "Send from (Settings › Email)",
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
        .to(address(&m.to, "To")?)
        .subject(m.subject);
    if let Some(r) = m.reply_to.as_deref().filter(|r| !r.trim().is_empty()) {
        b = b.reply_to(address(r, "Replies go to")?);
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
    let reach = Reach::for_settings();
    if reach == Reach::Anywhere {
        return transport(server, host, None)?
            .send(mail)
            .await
            .map(|_| ())
            .map_err(|e| explain(&e, server));
    }
    // A hosted Rollcall: the name is looked up once, here, refused if any
    // of its addresses is on the hosting's network, and the mail goes to an
    // address that was checked. Left to itself, lettre would look the name
    // up again and connect wherever that answer pointed. A refusal says
    // only why: nothing was connected to.
    let addrs = reach.resolve(host, 0).await.map_err(|e| {
        if crate::net::is_hosted_refusal(&e) {
            crate::net::HOSTED_ONLY.to_string()
        } else {
            format!("there's no mail server called {host}; check the host name")
        }
    })?;
    let mut last = None;
    for addr in addrs {
        match transport(server, host, Some(addr.ip()))?
            .send(mail.clone())
            .await
        {
            Ok(_) => return Ok(()),
            // Only a connection that was never made is tried at the next
            // address, as lettre does with a name's addresses: after that
            // the mail may have gone.
            Err(e) if e.to_string().starts_with("Connection error") => last = Some(e),
            Err(e) => return Err(explain(&e, server)),
        }
    }
    Err(match last {
        Some(e) => explain(&e, server),
        None => format!("there's no mail server called {host}; check the host name"),
    })
}

/// The connection to the mail server `host`, as Settings › Email describes
/// it. With `pinned`, it connects to that address and to nothing else,
/// while TLS still asks for, and checks the certificate against, `host`.
fn transport(
    server: &ServerRow,
    host: &str,
    pinned: Option<IpAddr>,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
    let security = server.smtp_security.as_str();
    let builder = match pinned {
        None => match security {
            "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
            "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                host,
            )),
            _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
        },
        // What `relay` and `starttls_relay` do, with the address to
        // connect to apart from the name the certificate is for.
        Some(ip) => {
            let to = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(ip.to_string());
            match security {
                "tls" => TlsParameters::new(host.to_string())
                    .map(|tls| to.port(SUBMISSIONS_PORT).tls(Tls::Wrapper(tls))),
                "none" => Ok(to),
                _ => TlsParameters::new(host.to_string())
                    .map(|tls| to.port(SUBMISSION_PORT).tls(Tls::Required(tls))),
            }
        }
    };
    let mut builder = builder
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
    Ok(builder.build())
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

    /// A connection given its address goes there, whatever the name would
    /// resolve to, and TLS is still asked for the name: the certificate is
    /// checked against the mail server's name, not the address.
    #[tokio::test]
    async fn a_pinned_connection_goes_to_its_address_under_the_servers_name() {
        for security in ["tls", "starttls", "none"] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let heard = tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let (mut tcp, _) = listener.accept().await.unwrap();
                if security != "tls" {
                    // Enough SMTP to be asked for TLS, or to be sent mail.
                    let mut buf = [0u8; 512];
                    tcp.write_all(b"220 mail.example.com ESMTP\r\n").await.ok();
                    let _ = tcp.read(&mut buf).await;
                    tcp.write_all(b"250-mail.example.com\r\n250 STARTTLS\r\n")
                        .await
                        .ok();
                    let n = tcp.read(&mut buf).await.unwrap_or(0);
                    let said = String::from_utf8_lossy(&buf[..n]).to_string();
                    if security == "none" {
                        return said;
                    }
                    assert!(said.starts_with("STARTTLS"), "{said}");
                    tcp.write_all(b"220 Go ahead\r\n").await.ok();
                }
                let hello =
                    tokio_rustls::LazyConfigAcceptor::new(rustls::server::Acceptor::default(), tcp)
                        .await
                        .unwrap();
                hello
                    .client_hello()
                    .server_name()
                    .unwrap_or_default()
                    .to_string()
            });
            let server = ServerRow {
                // A name that resolves to nothing: only the address is used.
                smtp_host: Some("mail.example.invalid".into()),
                smtp_port: Some(port.into()),
                smtp_security: security.into(),
                ..server()
            };
            let mail = build(
                &server,
                Mail {
                    to: "pat@example.com".into(),
                    subject: "Hi".into(),
                    text: "Hello".into(),
                    ..Default::default()
                },
            )
            .unwrap();
            let pinned = transport(
                &server,
                "mail.example.invalid",
                Some("127.0.0.1".parse().unwrap()),
            )
            .unwrap();
            // The stand-in hangs up before any mail is taken.
            assert!(pinned.send(mail).await.is_err());
            let heard = heard.await.unwrap();
            match security {
                "none" => assert!(heard.starts_with("MAIL FROM"), "{heard}"),
                _ => assert_eq!(heard, "mail.example.invalid", "{security}"),
            }
        }
        // A connection that is never made is the error `send` goes on to
        // the next address for, and no other: this is how lettre words it.
        let closed = {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        let unanswered = ServerRow {
            smtp_port: Some(closed.into()),
            smtp_security: "none".into(),
            ..server()
        };
        let mail = build(
            &unanswered,
            Mail {
                to: "pat@example.com".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let e = transport(
            &unanswered,
            "mail.example.com",
            Some("127.0.0.1".parse().unwrap()),
        )
        .unwrap()
        .send(mail)
        .await
        .unwrap_err();
        assert!(e.to_string().starts_with("Connection error"), "{e}");

        // The ports are those of `relay` and `starttls_relay` unless one is set.
        let ip = Some("93.184.216.34".parse().unwrap());
        for security in ["tls", "starttls", "none"] {
            let server = ServerRow {
                smtp_security: security.into(),
                ..server()
            };
            let pinned = format!("{:?}", transport(&server, "mail.example.com", ip).unwrap());
            let named = format!(
                "{:?}",
                transport(&server, "mail.example.com", None).unwrap()
            );
            let port = |s: &str| -> Option<String> {
                let after = s.split("port: ").nth(1)?;
                Some(after.chars().take_while(char::is_ascii_digit).collect())
            };
            assert!(port(&named).is_some_and(|p| !p.is_empty()), "{named}");
            assert_eq!(port(&pinned), port(&named), "{security}");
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
        assert!(bad.unwrap_err().starts_with("To needs an email address"));
    }

    #[test]
    fn a_sender_name_may_have_a_comma() {
        let m = address("Sam's Prints, LLC <no_reply@example.com>", "Send from").unwrap();
        assert_eq!(m.name.as_deref(), Some("Sam's Prints, LLC"));
        assert_eq!(m.email.to_string(), "no_reply@example.com");
        let quoted = address("\"Shop, Inc\" <a@example.com>", "Send from").unwrap();
        assert_eq!(quoted.name.as_deref(), Some("Shop, Inc"));
        assert!(address("a@example.com", "To").unwrap().name.is_none());
        let built = build(
            &ServerRow {
                smtp_host: Some("mail.example.com".into()),
                smtp_from: Some("Sam's Prints, LLC <no_reply@example.com>".into()),
                ..Default::default()
            },
            Mail {
                to: "pat@example.com".into(),
                subject: "Hi".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let raw = String::from_utf8(built.formatted()).unwrap();
        assert!(raw.contains("<no_reply@example.com>"), "{raw}");
        for bad in ["Shop <nope>", "Shop <a@example.com", "", "Shop"] {
            assert!(address(bad, "Send from").is_err(), "{bad}");
        }
    }
}
