use super::*;
use crate::link::tests::{Connector, Tunnel};
use crate::list::{self, Gate, Suggestion, Via};
use crate::state::tests::Dir;
use crate::web::tests::{Page, json_of, message, page_with, request, send};
use axum::http::StatusCode;
use rollcall_link::discover::Found;
use rollcall_link::tunnel::frame::RefusalCode;
use std::net::IpAddr;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const KEY: &str = "rch_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SERIAL: &str = "01P00A123456789";

/// A page signed in: the page, and its session cookie.
async fn signed_in(page: Page) -> (Page, String) {
    let cookie = page.set_up().await;
    (page, cookie)
}

/// A page with the real API on a new store.
async fn plain() -> (Page, String) {
    signed_in(page_with(None, Api::new)).await
}

fn never_pairs() -> Pairer {
    Arc::new(|_, _, _| Box::pin(async { Err(PairError::Unreachable) }))
}

fn never_scans() -> Scanner {
    Arc::new(|_| Box::pin(async { Report::default() }))
}

fn found(kind: ConnectionKind, host: &str) -> Found {
    Found {
        kind,
        host: host.into(),
        name: None,
        serial: None,
        model: None,
    }
}

fn bambu(host: &str) -> Found {
    Found {
        serial: Some(SERIAL.into()),
        name: Some("Workshop P1P".into()),
        model: Some("P1P".into()),
        ..found(ConnectionKind::Bambu, host)
    }
}

fn never(_: IpAddr) -> bool {
    false
}

impl Page {
    async fn call(&self, method: &str, uri: &str, body: Option<Value>, cookie: &str) -> Response {
        send(&self.app, request(method, uri, body, Some(cookie))).await
    }

    async fn state(&self, cookie: &str) -> Value {
        let res = self.call("GET", "/api/state", None, cookie).await;
        assert_eq!(res.status(), StatusCode::OK);
        json_of(res).await
    }
}

#[tokio::test]
async fn approve_suggestion_adds_entry_and_sends_list() {
    // A connector paired and connected to a pretend Rollcall, with nothing
    // on its list yet.
    let mut connector = Connector::start(true, Vec::new());
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.list().await, Vec::new());
    let (page, cookie) = signed_in(page_with(Some(connector.store.clone()), Api::new)).await;

    connector
        .store
        .update(|s| {
            watch::offer(
                s,
                &[found(ConnectionKind::Moonraker, "192.168.1.30")],
                Utc::now(),
            );
        })
        .unwrap();
    let state = page.state(&cookie).await;
    let suggestion = state["suggestions"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(state["suggestions"][0]["found"]["host"], "192.168.1.30");

    let res = page
        .call(
            "POST",
            "/api/list",
            Some(json!({ "suggestion": suggestion })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let entry = json_of(res).await;
    assert_eq!(entry["host"], "192.168.1.30");
    assert_eq!(entry["ports"], json!([7125]));

    // On the list, no longer suggested, and Rollcall has it.
    let stored = connector.store.get();
    assert_eq!(stored.list.len(), 1);
    assert!(stored.suggestions.is_empty());
    assert_eq!(tunnel.list().await, list::to_wire(&stored.list));
    let state = page.state(&cookie).await;
    assert_eq!(state["list"][0]["id"], entry["id"]);
    assert_eq!(state["suggestions"], json!([]));

    // Approved once: the suggestion is gone.
    let again = page
        .call(
            "POST",
            "/api/list",
            Some(json!({ "suggestion": suggestion })),
            &cookie,
        )
        .await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);

    // Deleted: Rollcall is sent the empty list.
    let id = entry["id"].as_str().unwrap();
    let gone = page
        .call("DELETE", &format!("/api/list/{id}"), None, &cookie)
        .await;
    assert_eq!(gone.status(), StatusCode::NO_CONTENT);
    // The tunnel starts over, closing what was open to it, and the new
    // one is sent the empty list.
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.list().await, Vec::new());
    let missing = page
        .call("DELETE", &format!("/api/list/{id}"), None, &cookie)
        .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let not_an_id = page.call("DELETE", "/api/list/7", None, &cookie).await;
    assert_eq!(not_an_id.status(), StatusCode::NOT_FOUND);
    drop(connector.status);
}

#[tokio::test]
async fn by_hand_refuses_public_address_with_the_text() {
    let (page, cookie) = plain().await;
    let add = |body: Value| page.call("POST", "/api/list", Some(body), &cookie);

    let public = add(json!({ "kind": "moonraker", "host": "8.8.8.8", "port": 7125 })).await;
    assert_eq!(public.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        message(public).await,
        "Only addresses on your own network can be added: 10.x, 172.16-31.x, 192.168.x, 169.254.x, or IPv6 fc00::/7."
    );
    for port in [json!(0), json!(70000), Value::Null] {
        let res = add(json!({ "kind": "octoprint", "host": "192.168.1.9", "port": port })).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{port}");
        assert_eq!(message(res).await, "A port is a number from 1 to 65535.");
    }
    let kind = add(json!({ "kind": "makerbot", "host": "192.168.1.9", "port": 80 })).await;
    assert_eq!(kind.status(), StatusCode::BAD_REQUEST);
    assert!(page.store.get().list.is_empty());

    let ok =
        add(json!({ "kind": "moonraker", "host": "192.168.1.9", "port": 7125, "name": "Voron" }))
            .await;
    assert_eq!(ok.status(), StatusCode::CREATED);
    let entry = json_of(ok).await;
    assert_eq!(entry["name"], "Voron");
    assert_eq!(entry["kind"], "moonraker");
    // A Bambu Lab printer needs no port: it gets both of its own.
    let p1p = add(json!({ "kind": "bambu", "host": "192.168.1.10" })).await;
    assert_eq!(p1p.status(), StatusCode::CREATED);
    assert_eq!(json_of(p1p).await["ports"], json!([8883, 990]));
    // The same printer twice.
    let twice = add(json!({ "kind": "moonraker", "host": "192.168.1.9", "port": 7125 })).await;
    assert_eq!(twice.status(), StatusCode::CONFLICT);
    assert_eq!(message(twice).await, "That printer is already on the list.");
    assert_eq!(page.store.get().list.len(), 2);
}

#[tokio::test]
async fn moved_printer_is_offered_not_followed() {
    let (page, cookie) = plain().await;
    let old = Entry::from_found(&bambu("192.168.1.9")).unwrap();
    page.store.update(|s| s.list = vec![old.clone()]).unwrap();

    // The watch hears the same serial number at another address.
    page.store
        .update(|s| {
            watch::offer(s, &[bambu("192.168.1.20")], Utc::now());
        })
        .unwrap();
    let state = page.state(&cookie).await;
    let suggestion = &state["suggestions"][0];
    assert_eq!(suggestion["moves"], json!(old.id));
    assert_eq!(suggestion["found"]["host"], "192.168.1.20");
    let suggestion = suggestion["id"].as_str().unwrap().to_owned();

    // Offered only: the entry stays, and nothing reaches the new address.
    assert_eq!(page.store.get().list, std::slice::from_ref(&old));
    let gate = Gate::new(page.store.get().list);
    assert_eq!(
        gate.allows("192.168.1.20", 8883, &never),
        Err(RefusalCode::NotListed)
    );
    assert!(gate.allows("192.168.1.9", 8883, &never).is_ok());

    // Not a move for another entry.
    let other = Entry::by_hand(ConnectionKind::Bambu, "192.168.1.50", 0, None).unwrap();
    page.store.update(|s| s.list.push(other.clone())).unwrap();
    let wrong = page
        .call(
            "POST",
            &format!("/api/list/{}/move", other.id),
            Some(json!({ "suggestion": suggestion })),
            &cookie,
        )
        .await;
    assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        message(wrong).await,
        "That suggestion isn't this printer at a new address."
    );

    // Approved: the entry moves, and keeps its id.
    let moved = page
        .call(
            "POST",
            &format!("/api/list/{}/move", old.id),
            Some(json!({ "suggestion": suggestion })),
            &cookie,
        )
        .await;
    assert_eq!(moved.status(), StatusCode::OK);
    let entry = json_of(moved).await;
    assert_eq!(entry["id"], json!(old.id));
    assert_eq!(entry["host"], "192.168.1.20");
    let state = page.store.get();
    assert!(state.suggestions.is_empty());
    let gate = Gate::new(state.list);
    assert!(gate.allows("192.168.1.20", 8883, &never).is_ok());
    assert_eq!(
        gate.allows("192.168.1.9", 8883, &never),
        Err(RefusalCode::NotListed)
    );
}

#[tokio::test]
async fn scan_refuses_public_range_and_runs_one_at_a_time() {
    let (started_tx, mut started) = tokio::sync::mpsc::unbounded_channel::<Vec<Ipv4Addr>>();
    let release = Arc::new(tokio::sync::Notify::new());
    let held = release.clone();
    let scanner: Scanner = Arc::new(move |hosts| {
        let _ = started_tx.send(hosts);
        let held = held.clone();
        Box::pin(async move {
            held.notified().await;
            Report {
                found: vec![
                    found(ConnectionKind::Moonraker, "192.168.1.30"),
                    found(ConnectionKind::OctoPrint, "192.168.1.31:5000"),
                ],
                notes: Vec::new(),
            }
        })
    });
    let (page, cookie) = signed_in(page_with(None, |store, status| {
        Api::with(store, status, never_pairs(), scanner)
    }))
    .await;
    let scan = |range: &str| {
        page.call(
            "POST",
            "/api/scan",
            Some(json!({ "range": range })),
            &cookie,
        )
    };

    for (range, text) in [
        (
            "8.8.8.0/24",
            "Only addresses on your local network can be scanned.",
        ),
        (
            "192.168.0.0/16",
            "Scan at most 256 addresses (a /24) at a time.",
        ),
        (
            "printers",
            "Enter a range like 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address.",
        ),
    ] {
        let res = scan(range).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{range}");
        assert_eq!(message(res).await, text);
    }
    assert!(started.try_recv().is_err());

    let app = page.app.clone();
    let req = request(
        "POST",
        "/api/scan",
        Some(json!({ "range": "192.168.1.0/24" })),
        Some(&cookie),
    );
    let first = tokio::spawn(async move { send(&app, req).await });
    let hosts = started.recv().await.unwrap();
    assert_eq!(hosts.len(), 254);
    // Answered at once, not held until the first is over.
    let second = tokio::time::timeout(std::time::Duration::from_secs(5), scan("192.168.1.0/24"))
        .await
        .expect("answered while the first scan runs");
    assert_eq!(second.status(), StatusCode::CONFLICT);
    assert_eq!(message(second).await, "A scan is already running.");

    release.notify_one();
    let first = first.await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(json_of(first).await, json!({ "found": 2 }));
    let hosts: Vec<String> = page
        .store
        .get()
        .suggestions
        .iter()
        .map(|s| s.found.host.clone())
        .collect();
    assert_eq!(hosts, ["192.168.1.30", "192.168.1.31:5000"]);

    // Over: another may run.
    release.notify_one();
    assert_eq!(scan("192.168.1.30").await.status(), StatusCode::OK);
}

/// A pretend Rollcall that pairs with every code, and what it was asked.
fn pairs(asked: Arc<StdMutex<Vec<(String, String)>>>) -> Pairer {
    Arc::new(move |address, code, _| {
        asked.lock().unwrap().push((address.to_string(), code));
        Box::pin(async {
            Ok(Paired {
                key: KEY.into(),
                connector_id: Uuid::new_v4(),
            })
        })
    })
}

#[tokio::test]
async fn pair_with_http_is_refused() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let pairer: Pairer = Arc::new(move |_, _, _| {
        counted.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(PairError::Unreachable) })
    });
    let (page, cookie) = signed_in(page_with(None, |store, status| {
        Api::with(store, status, pairer, never_scans())
    }))
    .await;
    let before = page.store.get();
    let res = page
        .call(
            "POST",
            "/api/pair",
            Some(json!({ "address": "http://rollcall.example.com", "code": "ABCD-EFGH-JKLM" })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        message(res).await,
        "Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS."
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(page.store.get(), before);
    assert_eq!(page.store.key(), None);

    // Rollcall unreachable: nothing changes either.
    let res = page
        .call(
            "POST",
            "/api/pair",
            Some(json!({ "address": "https://rollcall.example.com", "code": "ABCD-EFGH-JKLM" })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(message(res).await, PairError::Unreachable.to_string());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(page.store.get(), before);
    assert_eq!(page.store.key(), None);
}

#[tokio::test]
async fn pairing_keeps_the_address_key_and_certificate() {
    let asked = Arc::new(StdMutex::new(Vec::new()));
    let pairer = pairs(asked.clone());
    let (page, cookie) = signed_in(page_with(None, |store, status| {
        Api::with(store, status, pairer, never_scans())
    }))
    .await;
    let certs = Dir::new();
    crate::web::cert::load_or_make(&certs.0).unwrap();
    let pem = std::fs::read_to_string(certs.0.join("tls/cert.pem")).unwrap();
    let pair = |body: Value| page.call("POST", "/api/pair", Some(body), &cookie);

    // A certificate that isn't one: refused before Rollcall is asked.
    let bad = pair(json!({
        "address": "https://rollcall.example.com",
        "code": "ABCD-EFGH-JKLM",
        "trust_pem": "not a certificate",
    }))
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        message(bad).await,
        crate::trust::TrustError::NoCertificate.to_string()
    );
    assert!(asked.lock().unwrap().is_empty());

    let done = pair(json!({
        "address": " HTTPS://Rollcall.Example.com/base/ ",
        "code": " ABCD-EFGH-JKLM ",
        "trust_pem": pem,
    }))
    .await;
    assert_eq!(done.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        *asked.lock().unwrap(),
        [(
            "https://rollcall.example.com/base".to_owned(),
            "ABCD-EFGH-JKLM".to_owned()
        )]
    );
    let state = page.store.get();
    assert_eq!(
        state.address.as_deref(),
        Some("https://rollcall.example.com/base")
    );
    assert_eq!(state.trust_pem.as_deref(), Some(pem.trim()));
    assert_eq!(page.store.key().as_deref(), Some(KEY));
    let shown = page.state(&cookie).await;
    assert_eq!(shown["trust"], true);
    assert_eq!(shown["address"], "https://rollcall.example.com/base");
    assert_eq!(shown["version"], crate::VERSION);

    // Paired already: refused, and Rollcall isn't asked.
    let again =
        pair(json!({ "address": "https://other.example.com", "code": "ABCD-EFGH-JKLM" })).await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(
        message(again).await,
        "This Rollcall Connector is already paired. Unpair it first."
    );
    assert_eq!(asked.lock().unwrap().len(), 1);

    // Neither the key nor the code is in the log.
    let logs = page.logs.text();
    assert!(!logs.contains(KEY), "{logs}");
    assert!(!logs.contains("ABCD-EFGH-JKLM"), "{logs}");
}

#[tokio::test]
async fn a_pairing_that_fails_says_why() {
    for (why, status) in [
        (PairError::Code, StatusCode::BAD_REQUEST),
        (PairError::Wait(42), StatusCode::TOO_MANY_REQUESTS),
        (PairError::Certificate, StatusCode::BAD_GATEWAY),
        (PairError::NotRollcall(404), StatusCode::BAD_GATEWAY),
    ] {
        let fails = why.clone();
        let pairer: Pairer = Arc::new(move |_, _, _| {
            let fails = fails.clone();
            Box::pin(async move { Err(fails) })
        });
        let (page, cookie) = signed_in(page_with(None, |store, status| {
            Api::with(store, status, pairer, never_scans())
        }))
        .await;
        let res = page
            .call(
                "POST",
                "/api/pair",
                Some(
                    json!({ "address": "https://rollcall.example.com", "code": "ABCD-EFGH-JKLM" }),
                ),
                &cookie,
            )
            .await;
        assert_eq!(res.status(), status, "{why:?}");
        if let PairError::Wait(_) = why {
            assert_eq!(res.headers()[header::RETRY_AFTER], "42");
        }
        assert_eq!(message(res).await, why.to_string());
        assert_eq!(page.store.key(), None);
        assert_eq!(page.store.get().address, None);
    }
}

#[tokio::test]
async fn unpair_keeps_the_list() {
    let (page, cookie) = plain().await;
    let entry = Entry::by_hand(ConnectionKind::Moonraker, "192.168.1.9", 7125, None).unwrap();
    page.store
        .update(|s| {
            s.list = vec![entry.clone()];
            s.address = Some("https://rollcall.example.com".into());
        })
        .unwrap();
    page.store.set_key(Some(KEY)).unwrap();

    let res = page.call("POST", "/api/unpair", None, &cookie).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.store.key(), None);
    let state = page.store.get();
    assert_eq!(state.list, [entry]);
    assert_eq!(
        state.address.as_deref(),
        Some("https://rollcall.example.com")
    );
    // Unpaired already: no error.
    let res = page.call("POST", "/api/unpair", None, &cookie).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn the_name_is_cleaned_and_at_most_64_characters() {
    let (page, cookie) = plain().await;
    let name = |name: &str| page.call("PUT", "/api/name", Some(json!({ "name": name })), &cookie);
    let res = name(" Gar\u{202E}age ").await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.store.get().name, "Garage");
    assert_eq!(page.state(&cookie).await["name"], "Garage");
    for (bad, text) in [
        ("", "Type a name for this Rollcall Connector."),
        ("\u{200B} ", "Type a name for this Rollcall Connector."),
        (&"x".repeat(65), "Use at most 64 characters."),
    ] {
        let res = name(bad).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(message(res).await, text);
    }
    assert_eq!(name(&"y".repeat(64)).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.store.get().name, "y".repeat(64));
    // Counted once cleaned: what can't be seen isn't counted.
    let hidden = format!("{}\u{200B}\u{202E}", "z".repeat(64));
    assert_eq!(name(&hidden).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.store.get().name, "z".repeat(64));
}

#[tokio::test]
async fn state_says_how_the_tunnel_is() {
    assert_eq!(
        status_json(&LinkStatus::Unpaired),
        json!({ "state": "unpaired" })
    );
    assert_eq!(
        status_json(&LinkStatus::Connecting),
        json!({ "state": "connecting" })
    );
    let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_798_329_600);
    assert_eq!(
        status_json(&LinkStatus::Connected { since: at }),
        json!({ "state": "connected", "since": "2026-12-27T00:00:00Z" })
    );
    assert_eq!(
        status_json(&LinkStatus::Waiting {
            until: at,
            reason: "Rollcall isn't answering.".into()
        }),
        json!({ "state": "waiting", "until": "2026-12-27T00:00:00Z", "reason": "Rollcall isn't answering." })
    );
    assert_eq!(
        status_json(&LinkStatus::Removed),
        json!({ "state": "removed", "reason": "This Rollcall Connector was removed from Rollcall. Pair it again." })
    );
    assert_eq!(
        status_json(&LinkStatus::NeedsUpdate),
        json!({ "state": "needs_update" })
    );

    // The routes need a session, and a change needs the header.
    let (page, cookie) = plain().await;
    let state = page.state(&cookie).await;
    assert_eq!(state["status"], json!({ "state": "unpaired" }));
    assert_eq!(state["trust"], false);
    assert_eq!(state["list"], json!([]));
    let signed_out = send(&page.app, request("GET", "/api/state", None, None)).await;
    assert_eq!(signed_out.status(), StatusCode::UNAUTHORIZED);
    let unmarked = send(
        &page.app,
        crate::web::tests::request_from(
            "POST",
            "/api/scan",
            Some(json!({ "range": "192.168.1.30" })),
            Some(&cookie),
            crate::web::tests::HOME,
            false,
        ),
    )
    .await;
    assert_eq!(unmarked.status(), StatusCode::FORBIDDEN);

    // A suggestion older than a day isn't shown, even before the watch
    // drops it.
    page.store
        .update(|s| {
            s.suggestions.push(Suggestion {
                id: Uuid::new_v4(),
                found: found(ConnectionKind::Moonraker, "192.168.1.30"),
                moves: None,
                source: None,
                via: Some(Via::Mdns),
                seen: Utc::now() - chrono::TimeDelta::hours(25),
            });
        })
        .unwrap();
    assert_eq!(page.state(&cookie).await["suggestions"], json!([]));
}

#[tokio::test]
async fn approving_a_move_moves_the_entry() {
    let (page, cookie) = plain().await;
    let old = Entry::from_found(&bambu("192.168.1.9")).unwrap();
    let mut voron = Entry::from_found(&found(ConnectionKind::Moonraker, "192.168.1.40")).unwrap();
    voron.name = Some("Voron".into());
    page.store
        .update(|s| {
            s.list = vec![old.clone(), voron.clone()];
            let heard = [
                bambu("192.168.1.20"),
                Found {
                    name: Some("Voron".into()),
                    ..found(ConnectionKind::Moonraker, "192.168.1.41:7126")
                },
            ];
            watch::offer(s, &heard, Utc::now());
        })
        .unwrap();
    let suggestions = page.store.get().suggestions;
    assert_eq!(suggestions[0].moves, Some(old.id));
    assert_eq!(suggestions[1].moves, Some(voron.id));

    for (suggestion, entry, host) in [
        (suggestions[0].id, &old, "192.168.1.20"),
        (suggestions[1].id, &voron, "192.168.1.41"),
    ] {
        let res = page
            .call(
                "POST",
                "/api/list",
                Some(json!({ "suggestion": suggestion })),
                &cookie,
            )
            .await;
        assert_eq!(res.status(), StatusCode::OK);
        let moved = json_of(res).await;
        assert_eq!(moved["id"], json!(entry.id));
        assert_eq!(moved["host"], host);
        // The entry keeps its ports.
        assert_eq!(moved["ports"], json!(entry.ports));
    }
    // No second entry: the old addresses are no longer reachable.
    let state = page.store.get();
    assert_eq!(state.list.len(), 2);
    assert!(state.suggestions.is_empty());
    let gate = Gate::new(state.list);
    assert_eq!(
        gate.allows("192.168.1.9", 8883, &never),
        Err(RefusalCode::NotListed)
    );
    assert_eq!(
        gate.allows("192.168.1.40", 7125, &never),
        Err(RefusalCode::NotListed)
    );
    assert!(gate.allows("192.168.1.20", 990, &never).is_ok());
    assert!(gate.allows("192.168.1.41", 7125, &never).is_ok());
}

#[tokio::test]
async fn a_move_is_sent_to_rollcall() {
    let old = Entry::from_found(&bambu("192.168.1.9")).unwrap();
    let mut connector = Connector::start(true, vec![old.clone()]);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    assert_eq!(tunnel.list().await[0].host, "192.168.1.9");
    let (page, cookie) = signed_in(page_with(Some(connector.store.clone()), Api::new)).await;
    connector
        .store
        .update(|s| {
            watch::offer(s, &[bambu("192.168.1.20")], Utc::now());
        })
        .unwrap();
    let suggestion = connector.store.get().suggestions[0].id;
    let res = page
        .call(
            "POST",
            &format!("/api/list/{}/move", old.id),
            Some(json!({ "suggestion": suggestion })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    // Moved: the tunnel starts over, and the new one has the new address.
    drop(tunnel);
    let mut tunnel = Tunnel::accept(connector.call().await.io).await;
    let sent = tunnel.list().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].host, "192.168.1.20");
    assert_eq!(sent[0].ports, [8883, 990]);
}

#[tokio::test]
async fn pairing_without_trust_pem_clears_the_saved_one() {
    let asked = Arc::new(StdMutex::new(Vec::new()));
    let pairer = pairs(asked);
    let (page, cookie) = signed_in(page_with(None, |store, status| {
        Api::with(store, status, pairer, never_scans())
    }))
    .await;
    let certs = Dir::new();
    crate::web::cert::load_or_make(&certs.0).unwrap();
    let pem = std::fs::read_to_string(certs.0.join("tls/cert.pem")).unwrap();
    page.store.update(|s| s.trust_pem = Some(pem)).unwrap();
    let res = page
        .call(
            "POST",
            "/api/pair",
            Some(json!({ "address": "https://rollcall.example.com", "code": "ABCD-EFGH-JKLM" })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.store.get().trust_pem, None);
    assert_eq!(page.state(&cookie).await["trust"], false);
}

#[tokio::test]
async fn a_pairing_that_cant_be_saved_says_to_remove_it_in_rollcall() {
    let connector_id = Uuid::new_v4();
    let pairer: Pairer = Arc::new(move |_, _, _| {
        Box::pin(async move {
            Ok(Paired {
                key: KEY.into(),
                connector_id,
            })
        })
    });
    let (page, cookie) = signed_in(page_with(None, |store, status| {
        Api::with(store, status, pairer, never_scans())
    }))
    .await;
    page.store
        .update(|s| s.address = Some("https://old.example.com".into()))
        .unwrap();
    // The key can't be written: a folder is where the file goes.
    std::fs::create_dir_all(page.dir.0.join(crate::state::KEY_FILE)).unwrap();
    let res = page
        .call(
            "POST",
            "/api/pair",
            Some(json!({ "address": "https://rollcall.example.com", "code": "ABCD-EFGH-JKLM" })),
            &cookie,
        )
        .await;
    assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let text = message(res).await;
    assert!(text.contains("Remove it in Rollcall"), "{text}");
    // Put back as it was here; Rollcall isn't asked to undo anything.
    assert_eq!(page.store.key(), None);
    assert_eq!(
        page.store.get().address.as_deref(),
        Some("https://old.example.com")
    );
    let logs = page.logs.text();
    let line = logs
        .lines()
        .find(|line| line.contains(&connector_id.to_string()))
        .unwrap_or_else(|| panic!("{logs}"));
    assert!(line.contains("ERROR"), "{line}");
    assert!(!logs.contains(KEY), "{logs}");
}

#[tokio::test]
async fn every_route_needs_a_session_and_the_header() {
    let (page, cookie) = plain().await;
    let id = Uuid::new_v4();
    let routes = [
        ("GET", "/api/state".to_owned(), None),
        (
            "POST",
            "/api/pair".to_owned(),
            Some(json!({ "address": "https://rollcall.example.com", "code": "ABCD-EFGH-JKLM" })),
        ),
        ("POST", "/api/unpair".to_owned(), None),
        (
            "PUT",
            "/api/name".to_owned(),
            Some(json!({ "name": "Garage" })),
        ),
        (
            "POST",
            "/api/list".to_owned(),
            Some(json!({ "kind": "moonraker", "host": "192.168.1.9", "port": 7125 })),
        ),
        (
            "POST",
            format!("/api/list/{id}/move"),
            Some(json!({ "suggestion": id })),
        ),
        ("DELETE", format!("/api/list/{id}"), None),
        (
            "POST",
            "/api/scan".to_owned(),
            Some(json!({ "range": "192.168.1.30" })),
        ),
    ];
    for (method, uri, body) in routes {
        let signed_out = send(&page.app, request(method, &uri, body.clone(), None)).await;
        assert_eq!(
            signed_out.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {uri}"
        );
        if method != "GET" {
            let unmarked = send(
                &page.app,
                crate::web::tests::request_from(
                    method,
                    &uri,
                    body,
                    Some(&cookie),
                    crate::web::tests::HOME,
                    false,
                ),
            )
            .await;
            assert_eq!(unmarked.status(), StatusCode::FORBIDDEN, "{method} {uri}");
        }
    }
    // Nothing above changed anything.
    let state = page.store.get();
    assert!(state.list.is_empty());
    assert_ne!(state.name, "Garage");
    assert_eq!(page.store.key(), None);
}

#[tokio::test]
async fn state_cleans_what_a_suggestion_says() {
    let (page, cookie) = plain().await;
    page.store
        .update(|s| {
            s.suggestions.push(Suggestion {
                id: Uuid::new_v4(),
                found: Found {
                    name: Some("Work\u{202E}shop\u{7}".into()),
                    serial: Some("01P00A\u{200B}123456789".into()),
                    model: Some("\u{FEFF} ".into()),
                    ..found(ConnectionKind::Bambu, "192.168.1.30")
                },
                moves: None,
                source: None,
                via: Some(Via::Mdns),
                seen: Utc::now(),
            });
        })
        .unwrap();
    let found = &page.state(&cookie).await["suggestions"][0]["found"];
    assert_eq!(found["name"], "Workshop");
    assert_eq!(found["serial"], SERIAL);
    assert_eq!(found["model"], Value::Null);
    assert_eq!(found["host"], "192.168.1.30");
}

#[tokio::test]
async fn state_says_how_each_suggestion_was_found() {
    let (page, cookie) = plain().await;
    let router: IpAddr = "192.168.1.1".parse().unwrap();
    page.store
        .update(|s| {
            let now = Utc::now();
            watch::offer_from(
                s,
                &[
                    // Announced by another device than the one it names.
                    (bambu("192.168.1.20"), Some(router), Via::Ssdp),
                    // Announced by the printer itself.
                    (
                        bambu("192.168.1.21"),
                        Some("192.168.1.21".parse().unwrap()),
                        Via::Ssdp,
                    ),
                    // An mDNS answer: who sent it isn't known.
                    (
                        found(ConnectionKind::Moonraker, "192.168.1.30:8080"),
                        None,
                        Via::Mdns,
                    ),
                ],
                now,
            );
            // A scan: the connector connected to it itself.
            watch::offer(
                s,
                &[found(ConnectionKind::OctoPrint, "192.168.1.40:5000")],
                now,
            );
            // Kept before suggestions said how they were found.
            for (host, source) in [("192.168.1.50", Some(router)), ("192.168.1.51", None)] {
                s.suggestions.push(Suggestion {
                    id: Uuid::new_v4(),
                    found: found(ConnectionKind::Moonraker, host),
                    moves: None,
                    source,
                    via: None,
                    seen: now,
                });
            }
        })
        .unwrap();
    let state = page.state(&cookie).await;
    let s = &state["suggestions"];
    let pick = |i: usize| {
        (
            s[i]["via"].clone(),
            s[i]["sender"].clone(),
            s[i]["ports"].clone(),
        )
    };
    assert_eq!(
        pick(0),
        (json!("ssdp"), json!("192.168.1.1"), json!([8883, 990]))
    );
    assert_eq!(pick(1), (json!("ssdp"), Value::Null, json!([8883, 990])));
    assert_eq!(pick(2), (json!("mdns"), Value::Null, json!([8080])));
    assert_eq!(pick(3), (json!("scan"), Value::Null, json!([5000])));
    // Not known: one with a sender came by SSDP; one without is treated
    // as unchecked, as mDNS is.
    assert_eq!(
        pick(4),
        (json!("ssdp"), json!("192.168.1.1"), json!([7125]))
    );
    assert_eq!(pick(5), (json!("mdns"), Value::Null, json!([7125])));
}
