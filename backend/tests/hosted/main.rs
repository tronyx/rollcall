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
const PRINTERS: &str =
    "On a hosted Rollcall, printers connect through a Rollcall helper on your own network.";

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

#[tokio::test]
async fn printers_are_not_followed_when_hosted() {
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

#[tokio::test]
async fn saving_a_printer_connection_is_refused_when_hosted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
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
        json!({ "kind": "moonraker", "host": "93.184.216.34", "enabled": true }),
        json!({ "kind": "moonraker", "host": "192.168.1.9", "enabled": false }),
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
        json!({ "kind": "bambu", "host": "93.184.216.34", "serial": "01P00B",
                "secret": "87654321", "enabled": true }),
        json!({ "kind": "moonraker", "host": "192.168.1.50", "enabled": false }),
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
