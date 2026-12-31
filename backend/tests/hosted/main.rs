//! A hosted Rollcall (`ROLLCALL_HOSTED`): it connects only to public
//! addresses, for every account, Admins included.
//!
//! The setting is one for the whole process, so these tests have a binary
//! of their own: every test here turns it on before anything else, by
//! getting its database from this file's [`test_db`], and the `api` tests
//! never do.

#[path = "../common/mod.rs"]
mod common;
use common::*;

use rollcall::net::Reach;
use rollcall::repo::accounts;

/// What a refused address says on a hosted Rollcall.
const HOSTED: &str = "This Rollcall is hosted, so it connects only to internet addresses, not to local network ones.";

/// A new database, on a Rollcall that is hosted. It takes the place of the
/// shared `test_db` here, so no test in this program can run without the
/// setting on.
async fn test_db() -> Db {
    rollcall::net::set_hosted(true);
    assert!(rollcall::net::hosted());
    common::test_db().await
}

/// What `app_settings.local_network_for_all` holds, whatever is read from it.
async fn stored_switch(pool: &Db) -> bool {
    pool.scalar(rollcall::db::q(
        "SELECT local_network_for_all FROM app_settings",
    ))
    .await
    .unwrap()
}

async fn store_switch(pool: &Db, on: bool) {
    pool.run(rollcall::db::q("UPDATE app_settings SET local_network_for_all = $1").bind(on))
        .await
        .unwrap();
}

#[tokio::test]
async fn an_admin_is_public_when_hosted() {
    let pool = test_db().await;
    let _app = app(pool.clone()).await;
    let admin = accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap();
    assert!(admin.is_admin);
    assert_eq!(
        accounts::reach(&pool, admin.id).await.unwrap(),
        Reach::Public
    );
    // And so is everyone else, with the switch on in the database or off.
    let (_, sam) = as_user(&pool, "sam").await;
    let sam = uuid::Uuid::parse_str(&sam).unwrap();
    for on in [false, true] {
        store_switch(&pool, on).await;
        assert_eq!(accounts::reach(&pool, sam).await.unwrap(), Reach::Public);
        assert_eq!(
            accounts::reach(&pool, admin.id).await.unwrap(),
            Reach::Public
        );
    }
    assert_eq!(Reach::for_settings(), Reach::Public);
}

#[tokio::test]
async fn the_local_network_switch_reads_off_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    store_switch(&pool, true).await;
    assert!(stored_switch(&pool).await);
    assert!(!accounts::local_network_for_all(&pool).await.unwrap());
    let (status, settings) = call(&app, Method::GET, "/admin/settings", None).await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["local_network_for_all"], false);
}

/// The pages ask this, to leave out what a hosted Rollcall can't do. Every
/// account is told, not only Admins.
#[tokio::test]
async fn about_says_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (status, about) = call(&app, Method::GET, "/about", None).await;
    assert_eq!(status, StatusCode::OK, "{about}");
    assert_eq!(about["hosted"], true, "{about}");
    let (sam, _) = as_user(&pool, "sam").await;
    let (status, about) = call(&sam, Method::GET, "/about", None).await;
    assert_eq!(status, StatusCode::OK, "{about}");
    assert_eq!(about["hosted"], true, "{about}");
}

/// The pages learn it with who is signed in, before they show anything.
/// Someone who isn't signed in isn't told what kind of Rollcall this is.
#[tokio::test]
async fn the_auth_status_says_hosted_only_to_a_signed_in_account() {
    let pool = test_db().await;
    let (sam, _) = as_user(&pool, "sam").await;
    let (status, body) = call(&sam, Method::GET, "/auth/status", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["username"], "sam", "{body}");
    assert_eq!(body["hosted"], true, "{body}");
    let anonymous = rollcall::routes::api(state(pool));
    let (status, _, body) = send(&anonymous, Method::GET, "/auth/status", None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["user"].is_null(), "{body}");
    assert!(body["hosted"].is_null(), "{body}");
}

#[tokio::test]
async fn turning_local_addresses_on_is_refused_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (status, body) = call(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": true, "registration_enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"]["message"],
        "This Rollcall is hosted, so local network addresses are always off."
    );
    assert!(!stored_switch(&pool).await);
    // Nothing else in a refused request is saved either.
    assert!(!accounts::registration_enabled(&pool).await.unwrap());

    // Off is taken, and stored: here over a value that was on.
    store_switch(&pool, true).await;
    let (status, settings) = call(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["local_network_for_all"], false);
    assert!(!stored_switch(&pool).await);
}

#[tokio::test]
async fn an_admin_cannot_save_a_private_channel_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    for url in [
        "http://127.0.0.1:1/",
        "http://localhost:1/",
        "http://192.168.1.10/hook",
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/notifications/channels",
            Some(json!({ "kind": "webhook", "name": "Hook", "url": url })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{url}: {body}");
        assert_eq!(body["error"]["message"], HOSTED, "{url}");
    }
    let (_, list) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");

    // Another account is told the same, not to ask an admin.
    let (sam, _) = as_user(&pool, "sam").await;
    let (status, body) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "http://127.0.0.1:1/" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);

    // A public address is saved as ever.
    let (status, body) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "https://93.184.216.34/hook" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// The reasons a connection gives when it is refused say it is hosted too.
#[tokio::test]
async fn a_refused_connection_says_it_is_hosted() {
    let _pool = test_db().await;
    assert_eq!(Reach::Public.why(), HOSTED);
    let e = Reach::Public.tcp_connect("127.0.0.1", 1).await.unwrap_err();
    assert!(e.to_string().contains(HOSTED), "{e}");
}

/// A channel saved before the Rollcall was hosted, or brought in by a
/// restore, never went through the check on saving. Nothing connects to
/// its address, for an Admin either.
#[tokio::test]
async fn an_admins_saved_private_channel_is_not_dialled_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let private = format!("http://{}/hook", listener.local_addr().unwrap());

    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "https://93.184.216.34/hook" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let id = channel["id"].as_str().unwrap();
    // Straight into the database, past the check on saving.
    pool.run(
        rollcall::db::q("UPDATE notification_channels SET url = $1 WHERE id = $2")
            .bind(private.as_str())
            .bind(uuid::Uuid::parse_str(id).unwrap()),
    )
    .await
    .unwrap();
    let (_, list) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert_eq!(list[0]["url"], private.as_str(), "{list}");

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{id}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"]["message"].as_str().unwrap().contains(HOSTED),
        "{body}"
    );
    // Nothing so much as connected.
    let came = tokio::time::timeout(std::time::Duration::from_millis(300), listener.accept()).await;
    assert!(came.is_err(), "something connected to {private}");
}

#[tokio::test]
async fn a_restore_cannot_turn_local_addresses_on_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    // A backup with the switch on, as one from a Rollcall that isn't hosted.
    store_switch(&pool, true).await;
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    store_switch(&pool, false).await;

    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    // The restore brought the value in, and it still reads off.
    assert!(stored_switch(&pool).await);
    assert!(!accounts::local_network_for_all(&pool).await.unwrap());
    let (_, settings) = call(&app, Method::GET, "/admin/settings", None).await;
    assert_eq!(settings["local_network_for_all"], false);
    let admin = accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        accounts::reach(&pool, admin.id).await.unwrap(),
        Reach::Public
    );
}

/// What a printer's connection says on a hosted Rollcall.
const PRINTERS: &str = "On a hosted Rollcall, printers connect through a Rollcall Connector on \
                        your own network. Choose it in the printer's connection.";

/// What a printer's card says while its connector isn't connected.
const AWAY: &str = "The Rollcall Connector this printer connects through isn't connected. \
                    Check that it's running on your network.";

/// What looking for printers says on a hosted Rollcall.
const NO_DISCOVERY: &str = "Looking for printers isn't available on a hosted Rollcall.";

const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SEEN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

async fn new_printer(app: &Router, name: &str) -> uuid::Uuid {
    let (status, printer) = call(
        app,
        Method::POST,
        "/printers",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    printer["id"].as_str().unwrap().parse().unwrap()
}

/// A connection straight into the database, turned on, as one saved before
/// the Rollcall was hosted or brought in by a restore.
async fn stored_connection(pool: &Db, printer: uuid::Uuid, kind: &str, host: &str) {
    pool.run(
        rollcall::db::q(
            "INSERT INTO printer_connections \
                 (printer_id, kind, host, serial, secret, enabled, job_logged, updated_at, \
                  cert_pin, cert_seen) \
             VALUES ($1, $2, $3, '01S00A', '12345678', true, false, $4, $5, $6)",
        )
        .bind(printer)
        .bind(kind)
        .bind(host)
        .bind(rollcall::db::now())
        .bind(PIN)
        .bind(SEEN),
    )
    .await
    .unwrap();
}

/// Everything about a connection that a save or a follower could change.
async fn stored(pool: &Db, printer: uuid::Uuid) -> String {
    let c = rollcall::repo::connections::get(pool, printer)
        .await
        .unwrap()
        .expect("the connection is still there");
    let slots = rollcall::repo::connections::slots(pool, printer)
        .await
        .unwrap();
    format!("{c:?} {slots:?}")
}

/// A hosted Rollcall follows no printer itself: a connection that names no
/// connector stays as it is saved, and waits.
#[tokio::test]
async fn hosted_printers_without_a_connector_stay_parked() {
    let pool = test_db().await;
    let state = state(pool.clone());
    let app = signed_in(state.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    // One at an address a hosted Rollcall refuses anyway, where a connection
    // would be seen, and one at a public address, which only this rule stops.
    let local = new_printer(&app, "Voron").await;
    let public = new_printer(&app, "X1C").await;
    stored_connection(
        &pool,
        local,
        "moonraker",
        &listener.local_addr().unwrap().to_string(),
    )
    .await;
    stored_connection(&pool, public, "bambu", "93.184.216.34").await;
    let before = (stored(&pool, local).await, stored(&pool, public).await);

    let offline = |live: rollcall::models::Live, when: &str| {
        assert_eq!(
            live.state,
            rollcall::models::LinkState::Offline,
            "{when}: {live:?}"
        );
        assert_eq!(live.message.as_deref(), Some(PRINTERS), "{when}");
    };
    state.printers.start_all().await;
    for id in [local, public] {
        offline(state.printers.live(id).await, "started");
    }
    // The same after a restore, and after a change to one of them.
    state.printers.restart_all().await;
    state.printers.reload(public).await;
    for id in [local, public] {
        offline(state.printers.live(id).await, "started again");
    }

    let (status, list) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    for c in list {
        assert_eq!(c["live"]["state"], "offline", "{c}");
        assert_eq!(c["live"]["message"], PRINTERS, "{c}");
        assert_eq!(c["enabled"], true, "{c}");
    }

    // Nothing so much as connected, and the rows are as they were.
    let came = tokio::time::timeout(std::time::Duration::from_millis(300), listener.accept()).await;
    assert!(came.is_err(), "something connected to the printer");
    assert_eq!(
        before,
        (stored(&pool, local).await, stored(&pool, public).await)
    );
}

/// On a hosted Rollcall a connection is saved only with the connector it
/// goes through: without one it is refused as before, whatever the
/// address. With one, an admin and a member may save it, at an address on
/// the connector's own network, which Rollcall doesn't check or connect to.
#[tokio::test]
async fn saving_a_hosted_connection_needs_a_connector() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = signed_in(st.clone()).await;
    let save = |printer: uuid::Uuid, body: Value| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::PUT,
                &format!("/printers/{printer}/connection"),
                Some(body),
            )
            .await
        }
    };

    // A new one, at a public address or a local one, on or off.
    let new = new_printer(&app, "Voron").await;
    for body in [
        json!({ "connector_id": null, "kind": "moonraker", "host": "93.184.216.34", "enabled": true }),
        json!({ "connector_id": null, "kind": "moonraker", "host": "192.168.1.9", "enabled": false }),
    ] {
        let (status, answer) = save(new, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["message"], PRINTERS);
    }
    assert!(
        rollcall::repo::connections::get(&pool, new)
            .await
            .unwrap()
            .is_none()
    );

    // One that is there keeps everything: a save of another address or
    // serial number would have forgotten its certificate.
    let old = new_printer(&app, "X1C").await;
    stored_connection(&pool, old, "bambu", "192.168.1.50").await;
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    put_in_printer(&app, &old.to_string(), 0, spool["id"].as_str().unwrap()).await;
    let before = stored(&pool, old).await;
    assert!(before.contains(PIN) && before.contains(SEEN), "{before}");
    assert!(before.contains("spool_id"), "{before}");
    for body in [
        json!({ "connector_id": null, "kind": "bambu", "host": "93.184.216.34", "serial": "01P00B",
                "secret": "87654321", "enabled": true }),
        json!({ "connector_id": null, "kind": "moonraker", "host": "192.168.1.50", "enabled": false }),
    ] {
        let (status, answer) = save(old, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["message"], PRINTERS);
    }
    assert_eq!(stored(&pool, old).await, before);

    // Nor is the certificate it was refused for trusted, by a click: this
    // Rollcall can't reach the printer to see either.
    let (status, answer) = call(
        &app,
        Method::POST,
        &format!("/printers/{old}/connection/trust-certificate"),
        Some(json!({ "certificate": SEEN })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(answer["error"]["message"], PRINTERS);
    assert_eq!(stored(&pool, old).await, before);

    // It is still listed, with its certificates.
    let (_, list) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["certificate"], PIN, "{list}");
    assert_eq!(list[0]["new_certificate"], SEEN, "{list}");
    assert_eq!(list[0]["slots"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["connector"], Value::Null, "{list}");

    // Through a connector it is saved: at a local address, which is the
    // connector's to reach, and with its certificate kept, as the printer is
    // the same one. Its access code was saved for a direct connection, so
    // it is entered again.
    let (connector, _, _) = workshop(&st, &app).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut through = json!({ "kind": "bambu", "host": "192.168.1.50", "serial": "01S00A",
                              "connector_id": connector, "enabled": true });
    let (status, answer) = save(old, through.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(
        answer["error"]["message"],
        "a Bambu Lab printer needs its LAN access code"
    );
    assert_eq!(stored(&pool, old).await, before);
    through["secret"] = json!("12345678");
    let (status, answer) = save(old, through).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["connector"]["id"], json!(connector.to_string()));
    assert_eq!(answer["connector"]["name"], "Workshop");
    assert_eq!(answer["certificate"], PIN, "{answer}");
    assert_eq!(answer["live"]["message"], AWAY, "{answer}");
    // A connector that isn't there is no connector.
    let mut gone = json!({ "connector_id": null, "kind": "moonraker", "host": "192.168.1.9" });
    gone["connector_id"] = json!(uuid::Uuid::new_v4());
    let (status, answer) = save(new, gone).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");

    // The certificate it was refused for can be trusted now: the connector
    // is how this Rollcall sees the printer.
    let (status, answer) = call(
        &app,
        Method::POST,
        &format!("/printers/{old}/connection/trust-certificate"),
        Some(json!({ "certificate": SEEN })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["certificate"], SEEN, "{answer}");

    // A member too, on a hosted Rollcall, whatever the switch holds; and a
    // name that is this machine's is as good as any: the connector looks it up.
    for on in [false, true] {
        store_switch(&pool, on).await;
        let (mel, _) = as_user_in(st.clone(), &format!("mel{on}")).await;
        let printer = new_printer(&mel, "Voron").await;
        let host = listener.local_addr().unwrap().to_string();
        let body = json!({ "kind": "moonraker", "host": host, "connector_id": connector });
        let uri = format!("/printers/{printer}/connection");
        let (status, answer) = call(&mel, Method::PUT, &uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["live"]["message"], AWAY, "{answer}");
        // Without the connector, no.
        let mut direct = body;
        direct["connector_id"] = Value::Null;
        let (status, answer) = call(&mel, Method::PUT, &uri, Some(direct)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["message"], PRINTERS);
        // A view-only account never.
        pool.run(
            rollcall::db::q("UPDATE users SET role = 'viewer' WHERE username = $1")
                .bind(format!("mel{on}")),
        )
        .await
        .unwrap();
        let body = json!({ "kind": "moonraker", "host": "192.168.1.9", "connector_id": connector });
        let (status, answer) = call(&mel, Method::PUT, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    }
    assert!(nothing_came(&listener).await, "something connected");
}

#[tokio::test]
async fn discovery_is_off_when_hosted() {
    let pool = test_db().await;
    // Something to find, were it to look.
    let state = AppState {
        discovery: Arc::new(rollcall::discover::Discovery::fixed(
            rollcall::discover::Report {
                found: vec![rollcall::discover::Found {
                    kind: rollcall::models::ConnectionKind::Bambu,
                    host: "192.168.1.50".into(),
                    name: None,
                    serial: None,
                    model: None,
                }],
                notes: Vec::new(),
            },
        )),
        ..state(pool.clone())
    };
    let admin = signed_in(state.clone()).await;
    // Another account is told the same, not to ask an admin.
    let (sam, _) = as_user_in(state, "sam").await;
    for (who, app) in [("an admin", &admin), ("a member", &sam)] {
        let (status, body) = call(app, Method::GET, "/printer-discovery", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{who}: {body}");
        assert_eq!(body["error"]["message"], NO_DISCOVERY, "{who}");
        // A range it would scan, and one it wouldn't: neither is looked at.
        for range in ["192.168.1.0/24", "8.8.8.0/24"] {
            let (status, body) = call(
                app,
                Method::POST,
                "/printer-discovery/scan",
                Some(json!({ "range": range })),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{who}, {range}: {body}");
            assert_eq!(body["error"]["message"], NO_DISCOVERY, "{who}, {range}");
        }
    }
}

/// The search itself finds nothing on a hosted Rollcall, whoever calls it.
#[tokio::test]
async fn nothing_looks_for_printers_when_hosted() {
    let _pool = test_db().await;
    let discovery = rollcall::discover::Discovery::fixed(rollcall::discover::Report {
        found: vec![rollcall::discover::Found {
            kind: rollcall::models::ConnectionKind::Bambu,
            host: "192.168.1.50".into(),
            name: None,
            serial: None,
            model: None,
        }],
        notes: vec!["a note".into()],
    });
    let heard = discovery.listen().await.expect("no other search runs");
    assert!(heard.found.is_empty() && heard.notes.is_empty());
    let answered = discovery
        .scan(vec![std::net::Ipv4Addr::new(192, 168, 1, 50)])
        .await
        .expect("no other search runs");
    assert!(answered.found.is_empty() && answered.notes.is_empty());
}

/// On a hosted Rollcall a connector is the way to a printer for members too,
/// with the local network switch stored on or off: they are shown the
/// connectors. A view-only account still isn't, and only an admin adds one.
#[tokio::test]
async fn members_see_the_connectors_when_hosted() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let (member, member_id) = as_user_in(st.clone(), "sam").await;
    let (viewer, viewer_id) = as_user_in(st.clone(), "vic").await;
    for (id, role) in [(&member_id, "member"), (&viewer_id, "viewer")] {
        let (status, body) = call(
            &admin,
            Method::PUT,
            &format!("/users/{id}"),
            Some(json!({ "role": role })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, made) = call(
        &admin,
        Method::POST,
        "/connectors",
        Some(json!({ "name": "Workshop" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");

    for on in [false, true] {
        store_switch(&pool, on).await;
        for app in [&admin, &member] {
            let (status, list) = call(app, Method::GET, "/connectors", None).await;
            assert_eq!(status, StatusCode::OK, "switch {on}: {list}");
            assert_eq!(list[0]["id"], made["id"], "{list}");
        }
        let (status, body) = call(&viewer, Method::GET, "/connectors", None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "switch {on}: {body}");
        for app in [&member, &viewer] {
            let (status, body) = call(
                app,
                Method::POST,
                "/connectors",
                Some(json!({ "name": "Mine" })),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "switch {on}: {body}");
        }
    }
}

/// A printer that isn't followed because the Rollcall is hosted isn't
/// away: nobody is told it is offline, and what was told before (as in a
/// restored backup) is cleared.
#[tokio::test]
async fn a_printer_not_followed_is_not_told_as_offline_when_hosted() {
    let pool = test_db().await;
    let state = state(pool.clone());
    state.notify.watch_printers(state.printers.clone());
    let app = signed_in(state.clone()).await;
    let me = accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;

    // A channel that wants it. Its address is a local one, put in past the
    // check on saving, so a send is refused before it connects and leaves
    // its reason with the channel: that is how a send is seen here.
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "https://93.184.216.34/hook" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let channel: uuid::Uuid = channel["id"].as_str().unwrap().parse().unwrap();
    pool.run(
        rollcall::db::q("UPDATE notification_channels SET url = $1 WHERE id = $2")
            .bind("http://127.0.0.1:9/hook")
            .bind(channel),
    )
    .await
    .unwrap();

    let printer = new_printer(&app, "X1C").await;
    stored_connection(&pool, printer, "bambu", "93.184.216.34").await;
    state.printers.start_all().await;
    assert_eq!(
        state.printers.live(printer).await.state,
        rollcall::models::LinkState::Offline
    );
    // Long enough away to be told, were it counted.
    state
        .notify
        .set_offline_grace(std::time::Duration::from_millis(1));
    state.notify.scan(me).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    state.notify.scan(me).await.unwrap();
    state.notify.scan(me).await.unwrap();

    let error: Option<String> = pool
        .scalar(
            rollcall::db::q("SELECT last_error FROM notification_channels WHERE id = $1")
                .bind(channel),
        )
        .await
        .unwrap();
    assert_eq!(error, None, "something was sent");
    let told = rollcall::repo::notifications::told(&pool, me)
        .await
        .unwrap();
    assert!(told.is_empty(), "{told:?}");

    // Told before this Rollcall was hosted: it doesn't stay.
    let key = format!("offline:{printer}");
    rollcall::repo::notifications::remember(&pool, me, std::slice::from_ref(&key))
        .await
        .unwrap();
    state.notify.scan(me).await.unwrap();
    let told = rollcall::repo::notifications::told(&pool, me)
        .await
        .unwrap();
    assert!(told.is_empty(), "{told:?}");
}

/// Whether anything connects to `listener` in the next moment.
async fn nothing_came(listener: &tokio::net::TcpListener) -> bool {
    tokio::time::timeout(std::time::Duration::from_millis(300), listener.accept())
        .await
        .is_err()
}

/// The mail server an Admin sets may not be on the hosting's network: the
/// test email is refused with the reason alone, and nothing connects, so
/// the answer doesn't say whether anything is listening there.
#[tokio::test]
async fn smtp_to_a_private_address_is_refused_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    // A port nothing listens on: the answer is the same as for one that does.
    let closed = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    for security in ["none", "starttls", "tls"] {
        for (host, port) in [
            ("127.0.0.1", port),
            ("127.0.0.1", closed),
            ("[::1]", port),
            ("10.0.0.5", 25),
            ("169.254.169.254", 25),
        ] {
            let (status, saved) = call(
                &app,
                Method::PUT,
                "/admin/integrations",
                Some(json!({
                    "smtp_host": host, "smtp_port": port, "smtp_security": security,
                    "smtp_from": "rollcall@example.com",
                })),
            )
            .await;
            if status != StatusCode::OK {
                // A host the form doesn't take is no way in either.
                assert_eq!(status, StatusCode::BAD_REQUEST, "{host}: {saved}");
                continue;
            }
            let (status, body) = call(
                &app,
                Method::POST,
                "/admin/integrations/test-email",
                Some(json!({ "to": "pat@example.com" })),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::SERVICE_UNAVAILABLE,
                "{security} {host}: {body}"
            );
            assert_eq!(body["error"]["message"], HOSTED, "{security} {host}:{port}");
        }
    }
    assert!(nothing_came(&listener).await, "something connected");

    // An email channel's test says the same, and no more.
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "email", "name": "Mail", "target": "pat@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let (status, body) = call(
        &app,
        Method::POST,
        &format!(
            "/notifications/channels/{}/test",
            channel["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);

    // The same for mail anything else sends: a channel's, an invoice's.
    let server = rollcall::repo::notifications::server(&pool).await.unwrap();
    let e = rollcall::mail::send(
        &rollcall::repo::notifications::ServerRow {
            smtp_host: Some("127.0.0.1".into()),
            smtp_port: Some(port.into()),
            smtp_security: "none".into(),
            ..server
        },
        rollcall::mail::Mail {
            to: "pat@example.com".into(),
            subject: "Hi".into(),
            text: "Hello".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e, HOSTED);
    assert!(nothing_came(&listener).await, "something connected");
}

/// A name for a private address is refused like the address. `localhost`
/// is refused as it stands; any other name by what it resolves to, which
/// is looked up once and is where the connection then goes.
#[tokio::test]
async fn smtp_to_a_name_for_a_private_address_is_refused_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for host in ["localhost", "LOCALHOST", "mail.internal", "relay.localhost"] {
        let (status, saved) = call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({
                "smtp_host": host, "smtp_port": port, "smtp_security": "none",
                "smtp_from": "rollcall@example.com",
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{host}: {saved}");
        let (status, body) = call(
            &app,
            Method::POST,
            "/admin/integrations/test-email",
            Some(json!({ "to": "pat@example.com" })),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{host}: {body}");
        assert_eq!(body["error"]["message"], HOSTED, "{host}");
    }
    assert!(nothing_came(&listener).await, "something connected");

    // A name that looks public and resolves to a private address, as the
    // lookup would hand it over: refused, even among public addresses.
    // Email and the MQTT broker both get their addresses this way.
    let a = |s: &str| -> std::net::SocketAddr { s.parse().unwrap() };
    for addrs in [
        vec![a("127.0.0.1:25")],
        vec![a("10.0.0.5:25")],
        vec![a("93.184.216.34:25"), a("192.168.1.10:25")],
        vec![a("[fd00::1]:25")],
    ] {
        let e = Reach::for_settings()
            .checked("mail.example.com", addrs.clone())
            .unwrap_err();
        assert!(rollcall::net::is_hosted_refusal(&e), "{addrs:?}: {e}");
    }
    let public = vec![a("93.184.216.34:25")];
    assert_eq!(
        Reach::for_settings()
            .checked("mail.example.com", public.clone())
            .unwrap(),
        public
    );
}

/// The MQTT broker's status, once it is `want`.
async fn mqtt_status_is(app: &Router, want: &str) {
    let mut last = String::new();
    for _ in 0..200 {
        let (_, i) = call(app, Method::GET, "/admin/integrations", None).await;
        last = i["mqtt_status"].as_str().unwrap_or_default().to_string();
        if last == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the broker's status is {last:?}, not {want:?}");
}

#[tokio::test]
async fn the_mqtt_broker_cannot_be_private_when_hosted() {
    let pool = test_db().await;
    let state = state(pool.clone());
    state.notify.start(&state.events);
    let app = signed_in(state.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for (host, port, tls) in [
        ("127.0.0.1", port, "off"),
        ("localhost", port, "off"),
        ("127.0.0.1", port, "on"),
        ("10.0.0.5", 1883, "off"),
        ("broker.internal", 8883, "insecure"),
        // A name of one label is the hosting's own: not looked up.
        ("mosquitto", 1883, "off"),
    ] {
        // Off first, so the status below is this broker's.
        let (status, i) = call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({ "mqtt_enabled": false })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{i}");
        mqtt_status_is(&app, "off").await;
        let (status, i) = call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({
                "mqtt_enabled": true, "mqtt_host": host, "mqtt_port": port, "mqtt_tls": tls,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{host}: {i}");
        // The reason alone: not that it was refused, timed out or answered.
        mqtt_status_is(&app, &format!("error: {HOSTED}")).await;
    }
    assert!(nothing_came(&listener).await, "something connected");
}

#[tokio::test]
async fn backup_storage_cannot_be_private_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for (endpoint, path_style) in [
        (format!("http://127.0.0.1:{port}"), true),
        (format!("http://127.0.0.1:{port}"), false),
        (format!("http://localhost:{port}"), true),
        (format!("http://localhost:{port}"), false),
        (format!("http://[::1]:{port}"), true),
        ("http://192.168.1.10:9000".to_string(), true),
        ("https://minio.internal".to_string(), true),
    ] {
        let (status, saved) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(json!({
                "enabled": true, "endpoint": endpoint, "region": "eu-test-1",
                "bucket": "attic", "prefix": "rollcall", "access_key": "AKIDEXAMPLE",
                "secret_key": "secret", "path_style": path_style,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{endpoint}: {saved}");
        let (status, body) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{endpoint}: {body}");
        assert_eq!(body["error"]["message"], HOSTED, "{endpoint}");
    }
    assert!(nothing_came(&listener).await, "something connected");

    // A backup made now isn't copied there either, and says why.
    let endpoint = format!("http://127.0.0.1:{port}");
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(json!({
            "enabled": true, "endpoint": endpoint, "region": "eu-test-1",
            "bucket": "attic", "prefix": "rollcall", "access_key": "AKIDEXAMPLE",
            "secret_key": "secret", "path_style": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // (A backup whose copy fails answers 500, hosted or not.)
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{file}");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(
        overview["backups"].as_array().unwrap().len(),
        1,
        "{overview}"
    );
    assert_eq!(overview["remote"]["last_error"], HOSTED, "{overview}");
    assert!(nothing_came(&listener).await, "something connected");
}

#[tokio::test]
async fn the_local_ai_endpoint_cannot_be_private_when_hosted() {
    let pool = test_db().await;
    let state = state(pool.clone());
    let app = signed_in(state.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let private = format!("http://{}", listener.local_addr().unwrap());
    for url in [
        "http://localhost:11434",
        "http://127.0.0.1:11434/v1",
        "http://192.168.1.10:11434",
        "http://[::1]:11434",
        "http://169.254.169.254/latest",
        "http://ollama.internal:11434",
        "http://[::ffff:127.0.0.1]:11434",
        "http://ollama:11434",
        private.as_str(),
    ] {
        let (status, body) = call(
            &app,
            Method::PUT,
            "/admin/ai",
            Some(json!({ "provider": "local", "url": url, "model": "qwen2.5vl:7b" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {body}");
        assert_eq!(body["error"]["message"], HOSTED, "{url}");
    }
    let (_, ai) = call(&app, Method::GET, "/admin/ai", None).await;
    assert_eq!(ai["provider"], "none", "{ai}");
    assert_eq!(ai["url"], Value::Null, "{ai}");

    // A public one is saved as ever (nothing is asked of it on saving).
    let (status, ai) = call(
        &app,
        Method::PUT,
        "/admin/ai",
        Some(json!({
            "provider": "local", "url": "https://93.184.216.34/v1", "model": "qwen2.5vl:7b",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ai}");
    assert_eq!(ai["provider"], "local");

    // One saved before this Rollcall was hosted, or brought in by a
    // restore, is in use without having been checked: nothing is sent to
    // it, by address or by name, and the test says only why.
    for url in [private.clone(), private.replace("127.0.0.1", "localhost")] {
        pool.run(rollcall::db::q("UPDATE app_settings SET ai_url = $1").bind(url.as_str()))
            .await
            .unwrap();
        rollcall::repo::ai::apply(&pool, &state.scraper)
            .await
            .unwrap();
        let (status, body) = call(&app, Method::POST, "/admin/ai/test", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {body}");
        assert_eq!(body["error"]["message"], HOSTED, "{url}");
    }
    assert!(nothing_came(&listener).await, "something connected");
}

/// `SCRAPER_ALLOW_PRIVATE_HOSTS` is for a Rollcall on its owner's network.
/// A hosted one doesn't follow it.
#[tokio::test]
async fn the_link_parser_stays_public_when_hosted_even_if_allowed() {
    let pool = test_db().await;
    let allowed = ScraperConfig {
        allow_private_hosts: true,
        ..Default::default()
    };
    let state = AppState {
        scraper: Arc::new(ScraperService::new(&allowed, None, Arc::new(NoText)).unwrap()),
        ..state(pool.clone())
    };
    let app = signed_in(state).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for url in [
        format!("http://127.0.0.1:{port}/filament"),
        format!("http://localhost:{port}/filament"),
        "http://192.168.1.10/filament".to_string(),
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/filaments/parse-url",
            Some(json!({ "url": url })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {body}");
    }
    assert!(nothing_came(&listener).await, "something connected");

    // Nor by being sent there from a public page: the client keeps to
    // public addresses itself.
    let client = rollcall::scraper::fetch::build_client(&allowed).unwrap();
    let e = client
        .get(format!("http://localhost:{port}/filament"))
        .send()
        .await
        .unwrap_err();
    assert!(e.is_connect(), "{e:?}");
    assert!(nothing_came(&listener).await, "something connected");
}

/// A name of one label (`db`, `redis`) is one the hosting's own network
/// gives out. It is refused as it stands, without a lookup that would say
/// whether it is there, on every path: saving, connecting, the parser.
#[tokio::test]
async fn a_name_of_one_label_is_refused_unlooked_up_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    for name in ["db", "redis", "Postgres.", "rollcall-hosted-no-such-name"] {
        assert!(rollcall::net::is_local_name(name), "{name}");
        // The same answer whether or not the name is there: a lookup of the
        // last one would fail, which isn't refusing it.
        assert!(Reach::Public.refuses_target(name).await, "{name}");
        let e = Reach::for_settings().resolve(name, 25).await.unwrap_err();
        assert!(rollcall::net::is_hosted_refusal(&e), "{name}: {e}");
        let e = Reach::Public.tcp_connect(name, 25).await.unwrap_err();
        assert!(rollcall::net::is_hosted_refusal(&e), "{name}: {e}");
        let url = url::Url::parse(&format!("http://{name}:9000/")).unwrap();
        assert!(Reach::Public.refuses_literal(&url), "{name}");
        assert!(rollcall::net::is_private_literal(&url), "{name}");
    }
    // Addresses and names on the internet aren't names of one label.
    for public in ["93.184.216.34", "2606:4700::1111", "example.com"] {
        assert!(!rollcall::net::is_local_name(public), "{public}");
    }
    assert!(Reach::Public.resolve("93.184.216.34", 25).await.is_ok());

    // Saving a channel there (the check from before), and the parser.
    let (status, body) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "http://redis:6379/" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);
    let (status, body) = call(
        &app,
        Method::POST,
        "/filaments/parse-url",
        Some(json!({ "url": "http://rollcall-hosted-no-such-name/filament" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // The mail server.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": "rollcall-hosted-no-such-name", "smtp_security": "none",
            "smtp_from": "rollcall@example.com",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = call(
        &app,
        Method::POST,
        "/admin/integrations/test-email",
        Some(json!({ "to": "pat@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);
}

/// A model server on the internet can't send the request on to the
/// hosting's network: a redirect there is refused, by address or by name.
#[tokio::test]
async fn the_local_ai_endpoint_cannot_redirect_to_a_private_address_when_hosted() {
    use rollcall::scraper::local::{LocalConfig, LocalExtractor};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let _pool = test_db().await;
    let private = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let private_port = private.local_addr().unwrap().port();
    for to in [
        format!("http://127.0.0.1:{private_port}/v1/chat/completions"),
        format!("http://localhost:{private_port}/v1/chat/completions"),
        format!("http://[::ffff:127.0.0.1]:{private_port}/v1/chat/completions"),
    ] {
        // The model server, standing in for one on the internet: the name
        // is given this address past the lookup, in this test only.
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = server.local_addr().unwrap();
        let answer = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\n\
             Connection: close\r\n\r\n"
        );
        let asked = tokio::spawn(async move {
            let (mut socket, _) = server.accept().await.unwrap();
            let mut buf = vec![0u8; 64 * 1024];
            let _ = socket.read(&mut buf).await;
            socket.write_all(answer.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        });
        let client = LocalExtractor::client_builder()
            .resolve("ai.example.com", at)
            .build()
            .unwrap();
        let model = LocalExtractor::with_client(
            LocalConfig {
                url: format!("http://ai.example.com:{}", at.port()),
                model: "qwen2.5vl:7b".into(),
                api_key: None,
            },
            client,
        );
        let e = model
            .extract("https://example.com/sample", "PLA 1kg", &[])
            .await
            .unwrap_err();
        asked.await.unwrap();
        assert_eq!(format!("{e:#}"), HOSTED, "{to}");
    }
    assert!(nothing_came(&private).await, "something connected");
}

/// A name the lookup doesn't know (`.invalid` never resolves).
const NO_SUCH_NAME: &str = "rollcall-no-such-host.invalid";

/// A name that doesn't resolve is answered exactly as one that resolves to
/// a private address: a different answer would say which names the
/// hosting's own DNS knows.
#[tokio::test]
async fn a_name_that_does_not_resolve_is_answered_like_a_private_one_when_hosted() {
    let pool = test_db().await;
    let state = state(pool.clone());
    state.notify.start(&state.events);
    let app = signed_in(state.clone()).await;

    // The check itself: no address is the same as a private one.
    let private = Reach::Public
        .checked(NO_SUCH_NAME, vec!["10.0.0.5:25".parse().unwrap()])
        .unwrap_err()
        .to_string();
    let none = Reach::Public
        .checked(NO_SUCH_NAME, Vec::new())
        .unwrap_err()
        .to_string();
    assert_eq!(none, private);
    let unknown = Reach::Public
        .resolve(NO_SUCH_NAME, 25)
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(unknown, private);
    let e = Reach::Public
        .tcp_connect(NO_SUCH_NAME, 25)
        .await
        .unwrap_err();
    assert_eq!(e.to_string(), private);
    assert!(Reach::Public.refuses_target(NO_SUCH_NAME).await);
    assert!(
        Reach::Public
            .refuses_target(&format!("https://{NO_SUCH_NAME}/hook"))
            .await
    );

    // Saving a channel (the check on saving).
    let (status, body) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": format!("https://{NO_SUCH_NAME}/hook"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);

    // A channel that is there already, sent to.
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "https://93.184.216.34/hook" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let id = channel["id"].as_str().unwrap();
    pool.run(
        rollcall::db::q("UPDATE notification_channels SET url = $1 WHERE id = $2")
            .bind(format!("https://{NO_SUCH_NAME}/hook"))
            .bind(uuid::Uuid::parse_str(id).unwrap()),
    )
    .await
    .unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{id}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);

    // The mail server and the MQTT broker.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": NO_SUCH_NAME, "smtp_security": "starttls",
            "smtp_from": "rollcall@example.com",
            "mqtt_enabled": true, "mqtt_host": NO_SUCH_NAME, "mqtt_tls": "off",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = call(
        &app,
        Method::POST,
        "/admin/integrations/test-email",
        Some(json!({ "to": "pat@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);
    mqtt_status_is(&app, &format!("error: {HOSTED}")).await;

    // The backup storage, by its own name and with the bucket's on it.
    for path_style in [true, false] {
        let (status, saved) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(json!({
                "enabled": true, "endpoint": format!("https://{NO_SUCH_NAME}"),
                "region": "eu-test-1", "bucket": "attic", "prefix": "rollcall",
                "access_key": "AKIDEXAMPLE", "secret_key": "secret", "path_style": path_style,
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, body) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["message"], HOSTED);
    }

    // The model server: saved without a lookup, as any name with a dot is,
    // and refused when it is asked.
    let (status, ai) = call(
        &app,
        Method::PUT,
        "/admin/ai",
        Some(json!({
            "provider": "local", "url": format!("http://{NO_SUCH_NAME}:11434"),
            "model": "qwen2.5vl:7b",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ai}");
    let (status, body) = call(&app, Method::POST, "/admin/ai/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], HOSTED);

    // The link parser, in the words it has for a private address.
    let (status, body) = call(
        &app,
        Method::POST,
        "/filaments/parse-url",
        Some(json!({ "url": format!("https://{NO_SUCH_NAME}/filament") })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"]["message"],
        "refusing to fetch a private address"
    );
}

/// Whatever reach a caller names, a hosted Rollcall keeps to public
/// addresses: the lock doesn't depend on every caller asking for it.
#[tokio::test]
async fn no_reach_goes_past_public_when_hosted() {
    let _pool = test_db().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    for reach in [Reach::Anywhere, Reach::Network, Reach::Public] {
        for host in ["127.0.0.1", "localhost", "[::1]", "10.0.0.5", "db"] {
            let e = reach.tcp_connect(host, port).await.unwrap_err();
            assert!(
                rollcall::net::is_hosted_refusal(&e),
                "{reach:?} {host}: {e}"
            );
            assert!(reach.refuses_target(host).await, "{reach:?} {host}");
        }
        assert!(reach.refuses("192.168.1.20".parse().unwrap()), "{reach:?}");
        assert!(
            !reach.refuses("93.184.216.34".parse().unwrap()),
            "{reach:?}"
        );
        let url = |s: &str| url::Url::parse(s).unwrap();
        assert!(reach.refuses_literal(&url("http://10.0.0.5/")), "{reach:?}");
        assert!(reach.refuses_literal(&url("http://nas.lan/")), "{reach:?}");
        assert_eq!(reach.why(), HOSTED, "{reach:?}");

        let client = reach.client(reqwest::Client::builder()).build().unwrap();
        let e = client
            .get(format!("http://localhost:{port}/"))
            .send()
            .await
            .unwrap_err();
        assert!(rollcall::net::is_hosted_refusal(&e), "{reach:?}: {e:?}");
    }
    assert!(nothing_came(&listener).await, "something connected");
}

/// A connector is how a hosted Rollcall gets to a printer on a local network
/// address: the connector connects, on its own network, and Rollcall itself
/// still connects to no such address. Without the connector nothing does.
#[tokio::test]
async fn a_connector_reaches_a_local_address_when_hosted() {
    use common::fake_connector::{Allow, fake_connector};
    use rollcall::connect::dial::{Dial, DialError};
    use std::net::SocketAddr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    // A paired connector, and the tunnel on a real port.
    let (status, made) = call(
        &admin,
        Method::POST,
        "/connectors",
        Some(json!({ "name": "Workshop" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id: uuid::Uuid = made["id"].as_str().unwrap().parse().unwrap();
    let body = json!({"code": made["code"], "platform": "linux-x86_64", "version": "0.1.0"});
    let mut pair = Request::builder()
        .method(Method::POST)
        .uri("/connector/pair")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let from = SocketAddr::from(([203, 0, 113, 200], 40000));
    pair.extensions_mut()
        .insert(axum::extract::ConnectInfo(from));
    let answer = routes::api(st.clone()).oneshot(pair).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let paired = answer.into_body().collect().await.unwrap().to_bytes();
    let paired: Value = serde_json::from_slice(&paired).unwrap();
    let key = paired["key"].as_str().unwrap();
    let tunnel = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "ws://127.0.0.1:{}/connector/tunnel",
        tunnel.local_addr().unwrap().port()
    );
    let router = routes::api(st.clone());
    tokio::spawn(async move {
        axum::serve(
            tunnel,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });

    // A printer on the connector's network.
    let printer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = printer.local_addr().unwrap().port();
    let met = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = met.clone();
    tokio::spawn(async move {
        while let Ok((mut io, _)) = printer.accept().await {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = io.write_all(b"hi").await;
        }
    });
    let met = || met.load(std::sync::atomic::Ordering::SeqCst);

    let through = Dial::Connector {
        id,
        registry: st.connectors.clone(),
    };
    // No connector connected: nothing, and nothing directly either.
    let away = through.tcp("127.0.0.1", port).await.err().unwrap();
    assert!(matches!(away, DialError::ConnectorAway), "{away:?}");
    for reach in [Reach::Anywhere, Reach::Network, Reach::Public] {
        match Dial::from(reach).tcp("127.0.0.1", port).await {
            Err(DialError::Io(e)) => assert!(e.to_string().contains(HOSTED), "{reach:?}: {e}"),
            _ => panic!("{reach:?} wasn't refused as a hosted Rollcall refuses"),
        }
    }
    assert_eq!(met(), 0);

    let connector = fake_connector(&url, key, Allow::hosts(&[("127.0.0.1", &[port])])).await;
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| !l.2.is_empty())
    })
    .await;
    let mut io = through.tcp("127.0.0.1", port).await.unwrap();
    let mut hi = [0u8; 2];
    io.read_exact(&mut hi).await.unwrap();
    assert_eq!(&hi, b"hi");
    assert_eq!(connector.asked(), [("127.0.0.1".to_string(), port)]);
    // Only what is on the connector's list, on a hosted Rollcall too.
    let unlisted = through.tcp("localhost", port).await.err().unwrap();
    assert!(matches!(unlisted, DialError::Refused(_)), "{unlisted:?}");
    assert_eq!(connector.asked().len(), 1);

    connector.stop().await;
    until("the Rollcall Connector gone", || async {
        !st.connectors.connected(id)
    })
    .await;
    let away = through.tcp("127.0.0.1", port).await.err().unwrap();
    assert!(matches!(away, DialError::ConnectorAway), "{away:?}");
    assert_eq!(met(), 1, "only the Rollcall Connector connected, once");
}

/// A paired connector called Workshop (its id and key), and the address of
/// the tunnel on a real port.
async fn workshop(st: &AppState, admin: &Router) -> (uuid::Uuid, String, String) {
    use std::net::SocketAddr;
    let (status, made) = call(
        admin,
        Method::POST,
        "/connectors",
        Some(json!({ "name": "Workshop" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id: uuid::Uuid = made["id"].as_str().unwrap().parse().unwrap();
    let body = json!({"code": made["code"], "platform": "linux-x86_64", "version": "0.1.0"});
    let mut pair = Request::builder()
        .method(Method::POST)
        .uri("/connector/pair")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let from = SocketAddr::from(([203, 0, 113, 200], 40000));
    pair.extensions_mut()
        .insert(axum::extract::ConnectInfo(from));
    let answer = routes::api(st.clone()).oneshot(pair).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let paired = answer.into_body().collect().await.unwrap().to_bytes();
    let paired: Value = serde_json::from_slice(&paired).unwrap();
    let key = paired["key"].as_str().unwrap().to_string();
    let tunnel = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "ws://127.0.0.1:{}/connector/tunnel",
        tunnel.local_addr().unwrap().port()
    );
    let router = routes::api(st.clone());
    tokio::spawn(async move {
        axum::serve(
            tunnel,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (id, key, url)
}

/// A Moonraker with nothing printing and no history, on a port of this
/// machine.
async fn fake_moonraker() -> u16 {
    use axum::{Json, routing::get};
    let app = Router::new()
        .route(
            "/printer/objects/list",
            get(|| async {
                Json(json!({"result": {"objects": ["webhooks", "extruder", "print_stats"]}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|| async {
                Json(json!({"result": {"eventtime": 1.0, "status": {
                    "print_stats": {"state": "standby", "filename": ""},
                    "virtual_sdcard": {"progress": 0.0}}}}))
            }),
        )
        .route(
            "/server/history/list",
            get(|| async { Json(json!({"result": {"count": 0, "jobs": []}})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

/// Waits until the printer is online.
async fn online(st: &AppState, printer: uuid::Uuid) {
    for _ in 0..400 {
        if st.printers.live(printer).await.state == rollcall::models::LinkState::Online {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let live = st.printers.live(printer).await;
    panic!("the printer never came online: {live:?}");
}

/// On a hosted Rollcall a printer is followed through its connector, all of
/// it: a Bambu Lab printer's state over MQTT and its print file over FTPS,
/// data connections too, and a Klipper printer's HTTP API. Rollcall itself
/// connects to neither: every connection is one the connector opened.
#[tokio::test]
async fn a_printer_follows_through_a_connector_when_hosted() {
    use common::fake_connector::{Allow, Network, entry, fake_connector_on, hello};
    use rollcall::connect::bambu::{FTPS_PORT, MQTT_PORT};
    use std::collections::HashMap;

    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let (connector_id, key, url) = workshop(&st, &admin).await;

    let mut files = HashMap::new();
    files.insert(
        "/cache/Benchy.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "12.5"),
    );
    let sim = sim_bambu::start("01S00A", "12345678", files).await;
    let moonraker = fake_moonraker().await;
    // The address the Klipper printer is saved at is one this machine
    // answers on: were Rollcall to connect itself, it would be seen here.
    // On the connector's network the printers are somewhere else.
    let direct = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let saved_port = direct.local_addr().unwrap().port();
    // The same for the Bambu Lab printer's own port, where it is free.
    let direct_mqtt = tokio::net::TcpListener::bind(("127.0.0.1", MQTT_PORT))
        .await
        .ok();
    let network = Network {
        ports: HashMap::from([
            (MQTT_PORT, sim.mqtt_port),
            (FTPS_PORT, sim.ftps_port),
            (saved_port, moonraker),
        ]),
        ..Default::default()
    };
    let allow = Allow {
        entries: vec![
            entry("bambu", "127.0.0.1", &[MQTT_PORT, FTPS_PORT]),
            entry("moonraker", "127.0.0.1", &[saved_port]),
        ],
    };
    let connector = fake_connector_on(&url, &key, allow, hello("0.0.1"), network).await;
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.len() == 2)
    })
    .await;

    let x1c = new_printer(&admin, "X1C").await;
    let voron = new_printer(&admin, "Voron").await;
    for (printer, body) in [
        (
            x1c,
            json!({ "kind": "bambu", "host": "127.0.0.1", "serial": "01S00A",
                    "secret": "12345678", "connector_id": connector_id }),
        ),
        (
            voron,
            json!({ "kind": "moonraker", "host": format!("127.0.0.1:{saved_port}"),
                    "connector_id": connector_id }),
        ),
    ] {
        let uri = format!("/printers/{printer}/connection");
        let (status, answer) = call(&admin, Method::PUT, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["connector"]["name"], "Workshop", "{answer}");
    }
    online(&st, voron).await;
    online(&st, x1c).await;

    // A print on the Bambu Lab printer: its grams are in the 3MF, which
    // comes over FTPS.
    let send = |v: Value| sim.reports.send(v).unwrap();
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Benchy", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764500000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut list = Value::Null;
    for _ in 0..150 {
        list = call(&admin, Method::GET, "/prints", None).await.1;
        if list.as_array().is_some_and(|l| !l.is_empty()) && !list[0]["slots"][0].is_null() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let print = &list[0];
    assert_eq!(print["name"], "Benchy", "{list}");
    assert_eq!(print["slots"][0]["grams"].as_f64(), Some(12.5), "{print}");
    // Its key was learned, through the connector.
    let pin = rollcall::repo::connections::cert_pin(&pool, x1c).await;
    assert_eq!(pin.unwrap(), Some(sim.pin.clone()));

    // The connector opened all of it: MQTT, the FTPS login, data connections
    // on ports the printer chose, and the Klipper printer's port.
    let asked = connector.asked();
    assert!(
        asked.iter().all(|(host, _)| host == "127.0.0.1"),
        "{asked:?}"
    );
    let ports: Vec<u16> = asked.iter().map(|(_, port)| *port).collect();
    for port in [MQTT_PORT, FTPS_PORT, saved_port] {
        assert!(ports.contains(&port), "{port}: {asked:?}");
    }
    let known = [MQTT_PORT, FTPS_PORT, saved_port];
    let data: Vec<u16> = ports
        .iter()
        .copied()
        .filter(|p| !known.contains(p))
        .collect();
    assert!(!data.is_empty(), "no data connection: {asked:?}");
    assert!(data.iter().all(|p| *p >= 1024), "{asked:?}");
    // And Rollcall itself went nowhere.
    assert!(nothing_came(&direct).await, "Rollcall connected itself");
    if let Some(direct_mqtt) = &direct_mqtt {
        assert!(nothing_came(direct_mqtt).await, "Rollcall connected itself");
    }
    for printer in [x1c, voron] {
        st.printers.stop(printer).await;
    }
}

/// A printer that goes through a connector is followed on a hosted Rollcall,
/// so its owner is told when it is out of reach: here, because its connector
/// isn't connected. One with no connector beside it still isn't.
#[tokio::test]
async fn a_hosted_connector_printer_going_offline_is_told() {
    let pool = test_db().await;
    let st = state(pool.clone());
    st.notify.watch_printers(st.printers.clone());
    let app = signed_in(st.clone()).await;
    let me = accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    // A channel at a local address, put in past the check on saving: a
    // send is refused before it connects and leaves its reason there.
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": "https://93.184.216.34/hook" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let channel: uuid::Uuid = channel["id"].as_str().unwrap().parse().unwrap();
    pool.run(
        rollcall::db::q("UPDATE notification_channels SET url = $1 WHERE id = $2")
            .bind("http://127.0.0.1:9/hook")
            .bind(channel),
    )
    .await
    .unwrap();

    // Whether anything was sent: a send leaves its refusal with the channel.
    let sent = || async {
        let error: Option<String> = pool
            .scalar(
                rollcall::db::q("SELECT last_error FROM notification_channels WHERE id = $1")
                    .bind(channel),
            )
            .await
            .unwrap();
        error.is_some()
    };
    let scan = || async {
        st.notify.scan(me).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        st.notify.scan(me).await.unwrap();
        st.notify.scan(me).await.unwrap();
    };
    st.notify
        .set_offline_grace(std::time::Duration::from_millis(1));
    let offline = |printer: uuid::Uuid, why: &'static str| {
        let st = st.clone();
        async move {
            let live = st.printers.live(printer).await;
            assert_eq!(live.state, rollcall::models::LinkState::Offline);
            assert_eq!(live.message.as_deref(), Some(why));
        }
    };

    // One with no connector: left offline, and nobody is told.
    let alone = new_printer(&app, "X1C").await;
    stored_connection(&pool, alone, "bambu", "93.184.216.34").await;
    st.printers.reload(alone).await;
    offline(alone, PRINTERS).await;
    scan().await;
    assert!(!sent().await, "something was sent");
    // Nor does it count as a printer whose state changed.
    assert!(st.notify.printers_changed().await.is_empty());

    // One through a connector that isn't connected: away, and told.
    let (connector, _, _) = workshop(&st, &app).await;
    let through = new_printer(&app, "Voron").await;
    let (status, answer) = call(
        &app,
        Method::PUT,
        &format!("/printers/{through}/connection"),
        Some(json!({ "kind": "moonraker", "host": "192.168.1.9", "connector_id": connector })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    offline(through, AWAY).await;
    // It does: its owner is looked at.
    assert_eq!(
        st.notify
            .printers_changed()
            .await
            .into_iter()
            .collect::<Vec<_>>(),
        [me]
    );
    scan().await;
    assert!(sent().await, "nothing was sent");
}

/// Removing a connector turns its printers off where they stand: its tunnel
/// closes at once, their connections are off and name no connector, and
/// nothing connects to them. They stay so until someone chooses a connector.
#[tokio::test]
async fn removing_a_connector_parks_its_printers_without_dialling() {
    use common::fake_connector::{Allow, Network, entry, fake_connector_on, hello};
    use std::collections::HashMap;

    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let (connector_id, key, url) = workshop(&st, &admin).await;

    // Two printers, saved at addresses of this machine where a connection
    // from Rollcall itself would be seen.
    let mut printers = Vec::new();
    let mut ports = HashMap::new();
    for name in ["Voron", "Trident"] {
        let direct = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let saved_port = direct.local_addr().unwrap().port();
        ports.insert(saved_port, fake_moonraker().await);
        printers.push((new_printer(&admin, name).await, direct, saved_port));
    }
    let listed: Vec<u16> = printers.iter().map(|p| p.2).collect();
    let allow = Allow {
        entries: vec![entry("moonraker", "127.0.0.1", &listed)],
    };
    let network = Network {
        ports,
        ..Default::default()
    };
    let connector = fake_connector_on(&url, &key, allow, hello("0.0.1"), network).await;
    for (printer, _, port) in &printers {
        let body = json!({ "kind": "moonraker", "host": format!("127.0.0.1:{port}"),
                           "connector_id": connector_id });
        let uri = format!("/printers/{printer}/connection");
        let (status, answer) = call(&admin, Method::PUT, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    for (printer, _, _) in &printers {
        online(&st, *printer).await;
    }

    let removed_at = std::time::Instant::now();
    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(
        removed["disabled"].as_array().unwrap().len(),
        2,
        "{removed}"
    );
    let (_, closed) = connector.closed().await;
    assert!(
        removed_at.elapsed() < std::time::Duration::from_secs(1),
        "the tunnel took {:?} to close",
        removed_at.elapsed()
    );
    assert_eq!(closed.map(|c| c.0), Some(1008));
    assert!(!st.connectors.connected(connector_id));

    for (printer, direct, port) in &printers {
        let c = rollcall::repo::connections::get(&pool, *printer)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((c.enabled, c.connector_id), (false, None), "{c:?}");
        assert!(c.connector_removed, "{c:?}");
        let live = st.printers.live(*printer).await;
        assert_eq!(live.state, rollcall::models::LinkState::Off, "{live:?}");
        assert!(nothing_came(direct).await, "something connected");

        // Turning it on again takes a connector: the one that is gone is
        // none, and without one a hosted Rollcall saves nothing.
        let uri = format!("/printers/{printer}/connection");
        let host = format!("127.0.0.1:{port}");
        for (body, text) in [
            (
                json!({ "kind": "moonraker", "host": host, "connector_id": connector_id }),
                None,
            ),
            (
                json!({ "connector_id": null, "kind": "moonraker", "host": host,
                        "enabled": false }),
                Some(PRINTERS),
            ),
            // Directly is no way to a printer here, said or not.
            (
                json!({ "connector_id": null, "direct": true, "kind": "moonraker", "host": host }),
                Some(PRINTERS),
            ),
            (
                json!({ "connector_id": null, "kind": "moonraker", "host": host }),
                Some(PRINTERS),
            ),
        ] {
            let (status, answer) = call(&admin, Method::PUT, &uri, Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
            if let Some(text) = text {
                assert_eq!(answer["error"]["message"], text);
            }
        }
        let c = rollcall::repo::connections::get(&pool, *printer)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((c.enabled, c.connector_id), (false, None), "{c:?}");
        assert!(c.connector_removed, "{c:?}");
        assert!(nothing_came(direct).await, "something connected");
    }
}

/// On a hosted Rollcall, Find printers shows what the connectors have on
/// their lists and nothing else: Rollcall itself still looks nowhere, and
/// scans nothing. Members are shown them too, whatever the switch for
/// local network addresses was left at. Without a connector there is nothing
/// to find, as before.
#[tokio::test]
async fn hosted_find_printers_shows_only_connectors() {
    use common::fake_connector::{Allow, entry, fake_connector};
    use rollcall::tunnel::frame::ListEntry;

    let pool = test_db().await;
    // Something to find, were Rollcall to look itself.
    let st = AppState {
        discovery: Arc::new(rollcall::discover::Discovery::fixed(
            rollcall::discover::Report {
                found: vec![rollcall::discover::Found {
                    kind: rollcall::models::ConnectionKind::Bambu,
                    host: "192.168.1.50".into(),
                    name: None,
                    serial: None,
                    model: None,
                }],
                notes: vec!["a note".into()],
            },
        )),
        ..state(pool.clone())
    };
    let admin = signed_in(st.clone()).await;
    let (sam, _) = as_user_in(st.clone(), "sam").await;
    let (vic, vic_id) = as_user_in(st.clone(), "vic").await;
    let (status, body) = call(
        &admin,
        Method::PUT,
        &format!("/users/{vic_id}"),
        Some(json!({ "role": "viewer" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // No connector: nothing to find, for anyone.
    for app in [&admin, &sam] {
        let (status, body) = call(app, Method::GET, "/printer-discovery", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(body["error"]["message"], NO_DISCOVERY);
    }

    // A connector that is paired and away: nothing found, and why.
    let (connector_id, key, url) = workshop(&st, &admin).await;
    for app in [&admin, &sam] {
        let (status, body) = call(app, Method::GET, "/printer-discovery", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body,
            json!({
                "printers": [],
                "notes": ["Workshop isn't connected, so its printers aren't listed. \
                           Start the Rollcall Connector on your network."],
            })
        );
    }

    // Connected, with nothing on its list yet, as a connector is right after
    // it was paired: nothing found, and what to do about it.
    let connector = fake_connector(&url, &key, Allow::default()).await;
    for _ in 0..400 {
        if st.connectors.lists().len() == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    for app in [&admin, &sam] {
        let (status, body) = call(app, Method::GET, "/printer-discovery", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body,
            json!({
                "printers": [],
                "notes": ["Workshop has no printers on its list. Add your printers on the \
                           Rollcall Connector's own page."],
            })
        );
    }
    connector.stop().await;
    for _ in 0..400 {
        if st.connectors.lists().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let allow = Allow {
        entries: vec![
            ListEntry {
                name: Some("Voron".into()),
                ..entry("moonraker", "192.168.1.9", &[7125])
            },
            ListEntry {
                serial: Some("01P00A123456789".into()),
                model: Some("C11".into()),
                ..entry("bambu", "192.168.1.50", &[8883, 990])
            },
        ],
    };
    let _connector = fake_connector(&url, &key, allow).await;
    for _ in 0..400 {
        if st
            .connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.len() == 2)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let through = json!({ "id": connector_id, "name": "Workshop" });
    let expected = json!({
        "printers": [
            { "kind": "moonraker", "host": "192.168.1.9", "name": "Voron", "serial": null,
              "model": null, "set_up": false, "connector": through },
            { "kind": "bambu", "host": "192.168.1.50", "name": null,
              "serial": "01P00A123456789", "model": "C11", "set_up": false,
              "connector": through },
        ],
        "notes": [],
    });
    for on in [false, true] {
        store_switch(&pool, on).await;
        for (who, app) in [("an admin", &admin), ("a member", &sam)] {
            let (status, body) = call(app, Method::GET, "/printer-discovery", None).await;
            assert_eq!(status, StatusCode::OK, "{who}, switch {on}: {body}");
            assert_eq!(body, expected, "{who}, switch {on}");
            // A scan is Rollcall looking itself: still off.
            let (status, body) = call(
                app,
                Method::POST,
                "/printer-discovery/scan",
                Some(json!({ "range": "192.168.1.0/24" })),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{who}: {body}");
            assert_eq!(body["error"]["message"], NO_DISCOVERY, "{who}");
        }
        let (status, body) = call(&vic, Method::GET, "/printer-discovery", None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "switch {on}: {body}");
    }
}
