//! Finding printers on the local network: who may look, what comes back,
//! and which ranges a scan takes.

use super::*;
use rollcall::discover::{Discovery, Found, Report};
use rollcall::models::{ConnectionKind, Role};

const SERIAL: &str = "01P00A123456789";

fn bambu() -> Found {
    Found {
        kind: ConnectionKind::Bambu,
        host: "192.168.1.50".into(),
        name: Some("Workshop P1P".into()),
        serial: Some(SERIAL.into()),
        model: Some("C11".into()),
    }
}

fn octoprint() -> Found {
    Found {
        kind: ConnectionKind::OctoPrint,
        host: "192.168.1.60:5000".into(),
        name: Some("Ender".into()),
        serial: None,
        model: None,
    }
}

fn both() -> Report {
    Report {
        found: vec![bambu(), octoprint()],
        notes: Vec::new(),
    }
}

/// The app's state, finding `report` in place of the network.
fn finding(pool: Db, report: Report) -> AppState {
    AppState {
        discovery: Arc::new(Discovery::fixed(report)),
        ..state(pool)
    }
}

/// The API as a new account with `role`, made by an admin.
async fn with_role(state: AppState, username: &str, role: Role) -> Router {
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user_as(&state.pool, username, &hash, true, role)
        .await
        .unwrap();
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token(
        &state.pool,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&secret),
    )
    .await
    .unwrap();
    with_token(state, &secret)
}

fn scan_of(range: &str) -> Option<Value> {
    Some(json!({ "range": range }))
}

#[tokio::test]
async fn admins_see_found_printers() {
    let app = signed_in(finding(test_db().await, both())).await;
    let expected = json!({
        "printers": [
            {
                "kind": "bambu",
                "host": "192.168.1.50",
                "name": "Workshop P1P",
                "serial": SERIAL,
                "model": "C11",
                "set_up": false,
                "connector": null,
            },
            {
                "kind": "octoprint",
                "host": "192.168.1.60:5000",
                "name": "Ender",
                "serial": null,
                "model": null,
                "set_up": false,
                "connector": null,
            },
        ],
        "notes": [],
    });
    let (status, body) = call(&app, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, expected);

    for range in ["192.168.1.0/24", "192.168.1.20-192.168.1.40", "10.0.0.5"] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/printer-discovery/scan",
            scan_of(range),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{range}: {body}");
        assert_eq!(body, expected, "{range}");
    }
}

#[tokio::test]
async fn printers_already_added_are_marked() {
    let pool = test_db().await;
    let shared = finding(pool, both());
    let (admin, _) = as_user_in(shared.clone(), "admin").await;
    let sam = with_role(shared, "sam", Role::Member).await;

    // The Bambu Lab printer by its serial number, at an address it has
    // since left; the OctoPrint one by its address.
    for (name, connection) in [
        (
            "P1P",
            json!({ "connector_id": null, "kind": "bambu", "host": "192.168.1.77", "serial": SERIAL.to_lowercase(),
                    "secret": "12345678", "enabled": false }),
        ),
        (
            "Ender",
            json!({ "connector_id": null, "kind": "octoprint", "host": "192.168.1.60:5000", "secret": "key",
                    "enabled": false }),
        ),
    ] {
        let (_, printer) = call(
            &admin,
            Method::POST,
            "/printers",
            Some(json!({ "name": name })),
        )
        .await;
        let (status, body) = call(
            &admin,
            Method::PUT,
            &format!("/printers/{}/connection", printer["id"].as_str().unwrap()),
            Some(connection),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    for (path, method, body) in [
        ("/printer-discovery", Method::GET, None),
        (
            "/printer-discovery/scan",
            Method::POST,
            scan_of("192.168.1.0/24"),
        ),
    ] {
        let (status, found) = call(&admin, method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{found}");
        assert_eq!(found["printers"][0]["set_up"], true, "{found}");
        assert_eq!(found["printers"][1]["set_up"], true, "{found}");
    }

    // Set up by the admin, not by Sam: for Sam they are still to add.
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, found) = call(&sam, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["printers"][0]["set_up"], false, "{found}");
    assert_eq!(found["printers"][1]["set_up"], false, "{found}");
}

#[tokio::test]
async fn members_need_the_local_network_setting() {
    let pool = test_db().await;
    let shared = finding(pool, both());
    let (admin, _) = as_user_in(shared.clone(), "admin").await;
    let sam = with_role(shared.clone(), "sam", Role::Member).await;
    let vic = with_role(shared, "vic", Role::Viewer).await;
    let both_routes = || {
        [
            ("/printer-discovery", Method::GET, None),
            (
                "/printer-discovery/scan",
                Method::POST,
                scan_of("192.168.1.0/24"),
            ),
        ]
    };

    // Off on a new install: only an admin looks.
    for (path, method, body) in both_routes() {
        let (status, found) = call(&admin, method.clone(), path, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {found}");
        let (status, refused) = call(&sam, method.clone(), path, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {refused}");
        assert_eq!(refused["error"]["code"], "forbidden", "{path}");
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Settings › Accounts"),
            "{refused}"
        );
        let (status, refused) = call(&vic, method, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {refused}");
        assert_eq!(refused["error"]["code"], "view_only", "{path}");
    }

    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    for (path, method, body) in both_routes() {
        let (status, found) = call(&sam, method.clone(), path, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{path}: {found}");
        assert_eq!(found["printers"].as_array().unwrap().len(), 2, "{path}");
        let (status, refused) = call(&vic, method, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {refused}");
        assert_eq!(refused["error"]["code"], "view_only", "{path}");
    }
}

/// A token that only reads doesn't set Rollcall looking around the network.
#[tokio::test]
async fn a_read_only_token_does_not_look() {
    let app = routes::api(finding(test_db().await, both()));
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "ada", "password": "admin password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ada = cookie(&headers);
    let reads = auth::a3_token(&app, &ada, json!({ "name": "reads", "scope": "read" })).await;
    let full = auth::a3_token(&app, &ada, json!({ "name": "full", "scope": "full" })).await;

    let (status, _, body) = send(&app, Method::GET, "/printer-discovery", None, Some(reads)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "token_scope", "{body}");
    let (status, _, body) = send(&app, Method::GET, "/printer-discovery", None, Some(full)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_read_only_token_does_not_scan() {
    let app = routes::api(finding(test_db().await, both()));
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "ada", "password": "admin password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ada = cookie(&headers);
    let reads = auth::a3_token(&app, &ada, json!({ "name": "reads", "scope": "read" })).await;
    let full = auth::a3_token(&app, &ada, json!({ "name": "full", "scope": "full" })).await;

    let (status, _, body) = send(
        &app,
        Method::POST,
        "/printer-discovery/scan",
        scan_of("192.168.1.0/24"),
        Some(reads),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "token_scope", "{body}");
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/printer-discovery/scan",
        scan_of("192.168.1.0/24"),
        Some(full),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A request that goes away while it is looking (the page was closed)
/// doesn't keep the turn.
#[tokio::test]
async fn a_search_that_is_dropped_gives_up_its_turn() {
    let signal = Arc::new(tokio::sync::Notify::new());
    let st = AppState {
        discovery: Arc::new(Discovery::fixed_after(both(), signal.clone())),
        ..state(test_db().await)
    };
    let discovery = st.discovery.clone();
    let app = signed_in(st).await;

    for (path, method, body) in [
        ("/printer-discovery", Method::GET, None),
        (
            "/printer-discovery/scan",
            Method::POST,
            scan_of("192.168.1.0/24"),
        ),
    ] {
        // A search that doesn't end: the signal is never given to it.
        let running = tokio::spawn({
            let (app, method, body) = (app.clone(), method.clone(), body.clone());
            async move { call(&app, method, path, body).await }
        });
        let started = tokio::time::Instant::now();
        while discovery.turn().is_some() {
            assert!(started.elapsed().as_secs() < 10, "{path} never started");
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let (status, refused) = call(&app, method.clone(), path, body.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {refused}");

        running.abort();
        assert!(running.await.unwrap_err().is_cancelled(), "{path}");
        assert!(discovery.turn().is_some(), "{path} kept the turn");
        // The next one runs, and ends once it has its signal.
        signal.notify_one();
        let (status, found) = call(&app, method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {found}");
        assert_eq!(found["printers"].as_array().unwrap().len(), 2, "{path}");
    }
}

#[tokio::test]
async fn scan_refuses_bad_ranges() {
    let app = signed_in(finding(test_db().await, both())).await;
    const NOT_PARSED: &str =
        "Enter a range like 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address.";
    const NOT_PRIVATE: &str = "Only addresses on your local network can be scanned.";
    const TOO_BIG: &str = "Scan at most 256 addresses (a /24) at a time.";
    for (range, message) in [
        ("8.8.8.0/24", NOT_PRIVATE),
        ("127.0.0.0/24", NOT_PRIVATE),
        ("169.254.169.254", NOT_PRIVATE),
        ("192.168.0.0/16", TOO_BIG),
        ("192.168.1.0/16", TOO_BIG),
        ("192.168.1.250-192.168.2.5", TOO_BIG),
        ("banana", NOT_PARSED),
        ("", NOT_PARSED),
        ("192.168.1.0/33", NOT_PARSED),
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/printer-discovery/scan",
            scan_of(range),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{range}: {body}");
        assert_eq!(body["error"]["message"], message, "{range}");
        assert!(body.get("printers").is_none(), "{range}: {body}");
    }
}

#[tokio::test]
async fn notes_come_through() {
    let note = "Couldn't listen on UDP 2021 (another program is using it), so Bambu Lab \
                printers may be missing.";
    let report = Report {
        found: vec![octoprint()],
        notes: vec![note.into()],
    };
    let app = signed_in(finding(test_db().await, report)).await;
    for (path, method, body) in [
        ("/printer-discovery", Method::GET, None),
        (
            "/printer-discovery/scan",
            Method::POST,
            scan_of("192.168.1.0/24"),
        ),
    ] {
        let (status, found) = call(&app, method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{found}");
        assert_eq!(found["notes"], json!([note]), "{path}");
        assert_eq!(found["printers"].as_array().unwrap().len(), 1, "{path}");
    }
}

#[tokio::test]
async fn a_second_search_waits_its_turn() {
    let st = finding(test_db().await, both());
    let discovery = st.discovery.clone();
    let app = signed_in(st).await;
    let scan = || {
        call(
            &app,
            Method::POST,
            "/printer-discovery/scan",
            scan_of("192.168.1.0/24"),
        )
    };

    // A search is running: this holds its turn, as a running listen or
    // scan does.
    let turn = discovery.turn().expect("nothing is running yet");
    let (status, body) = scan().await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "Rollcall is already looking for printers. Try again in a few seconds."
    );
    // Listening waits its turn too.
    let (status, body) = call(&app, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "Rollcall is already looking for printers. Try again in a few seconds."
    );

    drop(turn);
    let (status, body) = scan().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // And a search that ended left the turn free.
    let (status, body) = call(&app, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = scan().await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A Rollcall that finds [`both`] on its own network, with an admin
/// signed in and a paired connector called Workshop: its id, its key and the
/// address of the tunnel.
async fn with_connector() -> (AppState, Router, uuid::Uuid, String, String) {
    let st = finding(test_db().await, both());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (id, key) = super::connectors::paired_connector(&admin, &nobody, "Workshop").await;
    let url = super::tunnel::serve(st.clone()).await;
    (st, admin, id.parse().unwrap(), key, url)
}

/// What a connector has on its list is found too, each printer with the
/// connector it is reached through, after what Rollcall heard itself. Every text
/// a connector sends is cleaned. Who is shown a connector's printers is who may
/// use a connector.
#[tokio::test]
async fn found_printers_include_the_connectors_lists() {
    use common::fake_connector::{Allow, entry, fake_connector};
    use rollcall::tunnel::frame::ListEntry;

    let (st, admin, connector, key, url) = with_connector().await;
    let sam = with_role(st.clone(), "sam", Role::Member).await;
    let vic = with_role(st.clone(), "vic", Role::Viewer).await;

    // A paired connector that isn't connected has no list: it is said so.
    let (status, body) = call(&admin, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["printers"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(
        body["notes"],
        json!([
            "Workshop isn't connected, so its printers aren't listed. Start the Rollcall \
             Connector on your network."
        ])
    );

    let allow = Allow {
        entries: vec![
            ListEntry {
                name: Some(format!(" Vor\u{7}on\n{} ", "x".repeat(200))),
                model: Some("\u{1b}[31mTrident".into()),
                ..entry("moonraker", "Voron.LAN", &[7125])
            },
            ListEntry {
                serial: Some(format!("{SERIAL}\r\n")),
                ..entry("bambu", "192.168.1.50", &[8883, 990])
            },
            // Not on the port its kind of printer usually has, and twice.
            entry("octoprint", "192.168.7.80", &[5000, 5001]),
            entry("prusalink", "fe80::1", &[8080]),
            // Nothing Rollcall could connect a printer with.
            entry("telnet", "192.168.7.81", &[23]),
            entry("moonraker", "192.168.7.82/admin", &[7125]),
        ],
    };
    let _connector = fake_connector(&url, &key, allow).await;
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| !l.2.is_empty())
    })
    .await;

    let through = json!({ "id": connector, "name": "Workshop" });
    let (status, body) = call(&admin, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["notes"], json!([]));
    let found = body["printers"].as_array().unwrap();
    // What Rollcall heard itself comes first, and names no connector.
    assert_eq!(found[0]["host"], "192.168.1.50");
    assert_eq!(found[1]["host"], "192.168.1.60:5000");
    assert!(
        found[..2].iter().all(|p| p["connector"].is_null()),
        "{body}"
    );
    let name = found[2]["name"].as_str().unwrap();
    assert_eq!(
        json!(found[2..]),
        json!([
            { "kind": "moonraker", "host": "voron.lan", "name": name, "serial": null,
              "model": "[31mTrident", "set_up": false, "connector": through },
            { "kind": "bambu", "host": "192.168.1.50", "name": null, "serial": SERIAL,
              "model": null, "set_up": false, "connector": through },
            { "kind": "octoprint", "host": "192.168.7.80:5000", "name": null, "serial": null,
              "model": null, "set_up": false, "connector": through },
            { "kind": "octoprint", "host": "192.168.7.80:5001", "name": null, "serial": null,
              "model": null, "set_up": false, "connector": through },
            { "kind": "prusalink", "host": "[fe80::1]:8080", "name": null, "serial": null,
              "model": null, "set_up": false, "connector": through },
        ]),
        "{body}"
    );
    assert!(
        name.starts_with("Voron") && name.chars().count() <= 64,
        "{name}"
    );
    assert!(!name.chars().any(char::is_control), "{name:?}");

    // A scan asks Rollcall's own network only: no connector is asked to look.
    let (status, body) = call(
        &admin,
        Method::POST,
        "/printer-discovery/scan",
        scan_of("192.168.1.0/24"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["printers"].as_array().unwrap().len(), 2, "{body}");
    assert!(
        body["printers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["connector"].is_null()),
        "{body}"
    );

    // Local network addresses are off for everyone else on a new install:
    // a member is shown neither half, and a view-only account never.
    let (status, body) = call(&sam, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
    let (status, body) = call(&vic, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "view_only");

    rollcall::repo::accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (status, body) = call(&sam, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["printers"].as_array().unwrap().len(), 7, "{body}");
    let (status, body) = call(&vic, Method::GET, "/printer-discovery", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

/// A printer on a connector's list is already added when one of your
/// printers connects to that address through that connector. The same
/// address on Rollcall's own network is another device.
#[tokio::test]
async fn a_connectors_printer_is_marked_by_its_connector_too() {
    use common::fake_connector::{Allow, entry, fake_connector};

    let (st, admin, connector, key, url) = with_connector().await;
    let allow = Allow {
        entries: vec![
            entry("octoprint", "192.168.1.60", &[5000]),
            entry("moonraker", "192.168.1.9", &[7125]),
        ],
    };
    let _connector = fake_connector(&url, &key, allow).await;
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.len() == 2)
    })
    .await;
    let set_up = |body: &Value| -> Vec<(String, bool, bool)> {
        let all = body["printers"].as_array().unwrap().iter();
        all.map(|p| {
            (
                p["host"].as_str().unwrap().to_string(),
                p["connector"].is_object(),
                p["set_up"].as_bool().unwrap(),
            )
        })
        .collect()
    };
    let connect = |name: &'static str, body: Value| {
        let admin = admin.clone();
        async move {
            let (status, printer) = call(
                &admin,
                Method::POST,
                "/printers",
                Some(json!({"name": name})),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{printer}");
            let uri = format!("/printers/{}/connection", printer["id"].as_str().unwrap());
            let (status, saved) = call(&admin, Method::PUT, &uri, Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
    };

    // Through the connector: only the connector's printer at that address.
    connect(
        "Voron",
        json!({"kind": "moonraker", "host": "192.168.1.9:7125", "connector_id": connector,
               "enabled": false}),
    )
    .await;
    let (_, body) = call(&admin, Method::GET, "/printer-discovery", None).await;
    assert_eq!(
        set_up(&body),
        [
            ("192.168.1.50".to_string(), false, false),
            ("192.168.1.60:5000".to_string(), false, false),
            ("192.168.1.60:5000".to_string(), true, false),
            ("192.168.1.9".to_string(), true, true),
        ],
        "{body}"
    );

    // From Rollcall itself: only the one it heard itself.
    connect(
        "Ender",
        json!({"kind": "octoprint", "host": "192.168.1.60:5000", "connector_id": null,
               "secret": "key", "enabled": false}),
    )
    .await;
    let (_, body) = call(&admin, Method::GET, "/printer-discovery", None).await;
    assert_eq!(
        set_up(&body),
        [
            ("192.168.1.50".to_string(), false, false),
            ("192.168.1.60:5000".to_string(), false, true),
            ("192.168.1.60:5000".to_string(), true, false),
            ("192.168.1.9".to_string(), true, true),
        ],
        "{body}"
    );
}
