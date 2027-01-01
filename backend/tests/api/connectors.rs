//! Connectors in the database: pairing codes, the connector a printer's
//! connection goes through, and backups.

use super::*;
use chrono::Duration;
use rollcall::auth::hash_secret;
use rollcall::db::{now, q};
use rollcall::models::{ConnectionKind, SaveConnection};
use rollcall::repo::{connections, connectors};
use uuid::Uuid;

const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HOST: &str = "192.168.1.50";

/// A connector waiting to be paired with `code`, good for ten minutes.
async fn pending(pool: &Db, name: &str, code: &str) -> Uuid {
    connectors::create_pending(
        pool,
        name,
        None,
        &hash_secret(code),
        now() + Duration::minutes(10),
    )
    .await
    .unwrap()
}

/// A paired connector whose key is `key`.
async fn paired(pool: &Db, name: &str, key: &str) -> Uuid {
    let code = format!("code for {name}");
    let id = pending(pool, name, &code).await;
    let got = connectors::redeem(pool, &hash_secret(&code), now(), &hash_secret(key))
        .await
        .unwrap();
    assert_eq!(got, Some(id));
    id
}

/// A printer with a Bambu Lab connection saved, turned off so nothing dials.
pub(crate) async fn bambu_printer(app: &Router, name: &str) -> Uuid {
    let (_, printer) = call(app, Method::POST, "/printers", Some(json!({"name": name}))).await;
    let id: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/printers/{id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01S00A",
                    "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    id
}

/// Turns the printer's connection on and sends it through `connector`, as
/// stored.
pub(crate) async fn through(pool: &Db, printer: Uuid, connector: Uuid) {
    pool.run(
        q("UPDATE printer_connections SET enabled = $2, helper_id = $3 WHERE printer_id = $1")
            .bind(printer)
            .bind(true)
            .bind(connector),
    )
    .await
    .unwrap();
}

fn bambu(host: &str) -> SaveConnection {
    SaveConnection {
        kind: ConnectionKind::Bambu,
        host: host.into(),
        serial: Some("01S00A".into()),
        username: None,
        secret: None,
        enabled: false,
        connector_id: Some(None),
        direct: false,
    }
}

/// [`bambu`], through `connector`.
fn bambu_through(host: &str, connector: Option<Uuid>) -> SaveConnection {
    SaveConnection {
        connector_id: Some(connector),
        ..bambu(host)
    }
}

#[tokio::test]
async fn a_code_redeems_once() {
    let pool = test_db().await;
    let id = pending(&pool, "Workshop", "7KQ2-MX9P-4TRD").await;
    let code = hash_secret("7KQ2-MX9P-4TRD");

    // Waiting: listed, not paired, and no key finds it.
    let listed = connectors::list(&pool).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id, listed[0].name.as_str()), (id, "Workshop"));
    assert!(!listed[0].paired);
    assert!(!listed[0].connected);

    // Another code pairs nothing.
    let wrong = connectors::redeem(&pool, &hash_secret("AAAA-BBBB-CCCC"), now(), &[1; 32])
        .await
        .unwrap();
    assert_eq!(wrong, None);

    let key = hash_secret("rch_first");
    assert_eq!(
        connectors::redeem(&pool, &code, now(), &key).await.unwrap(),
        Some(id)
    );
    // The second time it is used up, and the first key stays.
    let other = hash_secret("rch_second");
    assert_eq!(
        connectors::redeem(&pool, &code, now(), &other)
            .await
            .unwrap(),
        None
    );
    let connector = connectors::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(connector.id, id);
    assert!(connector.paired);
    assert!(connectors::by_key(&pool, &other).await.unwrap().is_none());

    // Its code is gone from the row.
    let (code_hash, expires): (Option<Vec<u8>>, Option<chrono::DateTime<chrono::Utc>>) = pool
        .one(q("SELECT code_hash, code_expires_at FROM helpers WHERE id = $1").bind(id))
        .await
        .unwrap();
    assert_eq!((code_hash, expires), (None, None));
}

#[tokio::test]
async fn an_expired_code_doesnt_redeem() {
    let pool = test_db().await;
    let code = hash_secret("7KQ2-MX9P-4TRD");
    let at = now();
    let id = connectors::create_pending(&pool, "Workshop", None, &code, at + Duration::minutes(10))
        .await
        .unwrap();
    let key = hash_secret("rch_key");
    for late in [Duration::minutes(10), Duration::minutes(11)] {
        assert_eq!(
            connectors::redeem(&pool, &code, at + late, &key)
                .await
                .unwrap(),
            None
        );
    }
    assert!(connectors::by_key(&pool, &key).await.unwrap().is_none());
    // Just inside its ten minutes it still works.
    let just = at + Duration::minutes(10) - Duration::seconds(1);
    assert_eq!(
        connectors::redeem(&pool, &code, just, &key).await.unwrap(),
        Some(id)
    );
}

#[tokio::test]
async fn a_connector_is_renamed_and_seen() {
    let pool = test_db().await;
    let key = hash_secret("rch_key");
    let id = paired(&pool, "Workshop", "rch_key").await;
    connectors::rename(&pool, id, " Garage ").await.unwrap();
    let at = now();
    connectors::seen(&pool, id, "linux-arm64", "0.1.0", 1, at)
        .await
        .unwrap();
    let h = connectors::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(h.name, "Garage");
    assert_eq!(h.platform.as_deref(), Some("linux-arm64"));
    assert_eq!(h.version.as_deref(), Some("0.1.0"));
    assert_eq!(h.protocol, Some(1));
    assert_eq!(h.last_seen_at, Some(at));

    assert!(connectors::rename(&pool, id, "  ").await.is_err());
    assert!(
        connectors::rename(&pool, Uuid::new_v4(), "Shed")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn removing_a_connector_turns_its_printers_off() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let connector = paired(&pool, "Workshop", "rch_key").await;
    let other = paired(&pool, "Garage", "rch_other").await;
    let printer = bambu_printer(&app, "X1C").await;
    let elsewhere = bambu_printer(&app, "P1S").await;
    through(&pool, printer, connector).await;
    through(&pool, elsewhere, other).await;

    // The database itself refuses to drop a connector that printers still use.
    assert!(
        pool.run(q("DELETE FROM helpers WHERE id = $1").bind(connector))
            .await
            .is_err()
    );

    assert_eq!(
        connectors::remove(&pool, connector).await.unwrap(),
        vec![printer]
    );
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert!(!c.enabled);
    assert_eq!(c.connector_id, None);
    assert!(
        connectors::by_key(&pool, &hash_secret("rch_key"))
            .await
            .unwrap()
            .is_none()
    );
    // Another connector's printer is left as it was.
    let c = connections::get(&pool, elsewhere).await.unwrap().unwrap();
    assert!(c.enabled);
    assert_eq!(c.connector_id, Some(other));
    let left = connectors::list(&pool).await.unwrap();
    assert_eq!(left.iter().map(|h| h.id).collect::<Vec<_>>(), vec![other]);

    // It is gone: removing it again finds nothing.
    assert!(connectors::remove(&pool, connector).await.is_err());
}

/// Removing a paired connector remembers its key, so a restore can't bring
/// it back. One that never paired has no key: nothing is remembered.
#[tokio::test]
async fn removing_a_connector_remembers_its_key() {
    let pool = test_db().await;
    let remembered = || async {
        let keys: Vec<Vec<u8>> = pool
            .column(q("SELECT key_hash FROM removed_helper_keys"))
            .await
            .unwrap();
        keys
    };
    let waiting = pending(&pool, "Garage", "7KQ2-MX9P-4TRD").await;
    assert!(connectors::remove(&pool, waiting).await.unwrap().is_empty());
    assert!(remembered().await.is_empty());

    let connector = paired(&pool, "Workshop", "rch_key").await;
    assert!(
        connectors::remove(&pool, connector)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(remembered().await, vec![hash_secret("rch_key").to_vec()]);
}

#[tokio::test]
async fn changing_only_the_connector_keeps_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let first = paired(&pool, "Workshop", "rch_key").await;
    let second = paired(&pool, "Garage", "rch_other").await;
    let printer = bambu_printer(&app, "X1C").await;
    assert!(
        connections::learn_pin(&pool, printer, HOST, "01S00A", PIN)
            .await
            .unwrap()
    );
    let me = connections::get(&pool, printer)
        .await
        .unwrap()
        .unwrap()
        .owner_id;

    // The printer's connection is a direct one so far. Between a connector
    // and none the access code is entered again; the key stays even so.
    for (connector, crosses) in [(Some(first), true), (Some(second), false), (None, true)] {
        let save = SaveConnection {
            secret: crosses.then(|| "12345678".into()),
            ..bambu_through(HOST, connector)
        };
        connections::save(&pool, me, printer, save).await.unwrap();
        let c = connections::get(&pool, printer).await.unwrap().unwrap();
        assert_eq!(c.connector_id, connector);
        assert_eq!(c.cert_pin.as_deref(), Some(PIN), "{connector:?}");
    }

    // Another address is another printer, through a connector as without one.
    let moved = SaveConnection {
        secret: Some("12345678".into()),
        ..bambu_through("192.168.1.51", Some(first))
    };
    connections::save(&pool, me, printer, moved).await.unwrap();
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.connector_id, Some(first));
    assert_eq!(c.cert_pin, None);
}

/// A save through the API says how the printer is reached: one that names
/// a connector goes through it, and one that says `null` connects directly,
/// whatever the connection did before.
#[tokio::test]
async fn saving_through_the_api_names_the_connector() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let connector = paired(&pool, "Workshop", "rch_key").await;
    let printer = bambu_printer(&app, "X1C").await;
    let uri = format!("/printers/{printer}/connection");
    // Each save crosses between a connector and none, so each brings the code.
    let body = json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01S00A",
                      "secret": "12345678", "enabled": false});
    let mut named = body.clone();
    named["connector_id"] = json!(connector);
    for (body, want) in [(named, Some(connector)), (body, None)] {
        let (status, body) = call(&app, Method::PUT, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let c = connections::get(&pool, printer).await.unwrap().unwrap();
        assert_eq!(c.connector_id, want);
    }
}

#[tokio::test]
async fn connectors_are_backed_up_without_codes() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let (uploads, backups) = (test_upload_dir(), test_upload_dir());
    st.uploads = Arc::new(uploads.clone());
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;

    let key = hash_secret("rch_key");
    let connector = paired(&pool, "Workshop", "rch_key").await;
    connectors::seen(&pool, connector, "linux-arm64", "0.1.0", 1, now())
        .await
        .unwrap();
    let tester = rollcall::repo::accounts::find_by_username(&pool, "tester").await;
    let owner = tester.unwrap().unwrap().id;
    connectors::set_slices_owner(&pool, connector, Some(owner))
        .await
        .unwrap();
    let waiting = pending(&pool, "Garage", "7KQ2-MX9P-4TRD").await;
    let printer = bambu_printer(&app, "X1C").await;
    pool.run(
        q("UPDATE printer_connections SET helper_id = $2 WHERE printer_id = $1")
            .bind(printer)
            .bind(connector),
    )
    .await
    .unwrap();

    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();

    // Since the backup: the connector was renamed and said it is something
    // else, its printer was moved off it, and another was added. (One
    // removed since doesn't come back: see `tunnel.rs`.)
    connectors::rename(&pool, connector, "Barn").await.unwrap();
    connectors::set_slices_owner(&pool, connector, None)
        .await
        .unwrap();
    connectors::seen(&pool, connector, "linux-x86_64", "0.2.0", 2, now())
        .await
        .unwrap();
    pool.run(
        q(
            "UPDATE printer_connections SET helper_id = NULL, helper_removed = $2 \
           WHERE printer_id = $1",
        )
        .bind(printer)
        .bind(true),
    )
    .await
    .unwrap();
    let later = paired(&pool, "Shed", "rch_later").await;

    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");

    // The paired connector is back with its name and its key, and the printer
    // goes through it again.
    let h = connectors::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!((h.id, h.name.as_str()), (connector, "Workshop"));
    assert_eq!(h.platform.as_deref(), Some("linux-arm64"));
    assert_eq!(h.protocol, Some(1));
    assert_eq!(h.slices_owner_id, Some(owner));
    assert!(h.paired);
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.connector_id, Some(connector));
    // It hadn't lost its connector when the backup was made.
    assert!(!c.connector_removed, "{c:?}");

    // The one that was waiting had only a code, which a backup doesn't
    // hold, so it could never be paired: it is gone, like the one added
    // since, and its code pairs nothing.
    let listed = connectors::list(&pool).await.unwrap();
    assert_eq!(
        listed.iter().map(|h| (h.id, h.paired)).collect::<Vec<_>>(),
        vec![(connector, true)]
    );
    assert!(listed.iter().all(|h| h.id != waiting && h.id != later));
    let codes: i64 = pool
        .scalar(q(
            "SELECT count(*) FROM helpers WHERE code_hash IS NOT NULL \
                   OR code_expires_at IS NOT NULL",
        ))
        .await
        .unwrap();
    assert_eq!(codes, 0);
    let again = connectors::redeem(
        &pool,
        &hash_secret("7KQ2-MX9P-4TRD"),
        now(),
        &hash_secret("rch_new"),
    )
    .await
    .unwrap();
    assert_eq!(again, None);

    // That a printer lost its connector is in a backup too: a restore doesn't
    // make it a connection that never had one. So is whether it was on.
    pool.run(
        q("UPDATE printer_connections SET enabled = $2 WHERE printer_id = $1")
            .bind(printer)
            .bind(true),
    )
    .await
    .unwrap();
    assert_eq!(
        connectors::remove(&pool, connector).await.unwrap(),
        vec![printer]
    );
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap();
    pool.run(
        q(
            "UPDATE printer_connections SET helper_removed = $2, enabled_before_removal = $2 \
           WHERE printer_id = $1",
        )
        .bind(printer)
        .bind(false),
    )
    .await
    .unwrap();
    let uri = format!("/admin/backups/{name}/restore");
    let (status, r) = call(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(
        (c.enabled, c.connector_id, c.connector_removed),
        (false, None, true)
    );
    assert!(c.enabled_before_removal, "{c:?}");
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

/// A save that names a connector which was removed meanwhile, or one that
/// never paired, saves nothing: the connection the removal turned off is
/// not turned on again, through the connector or without it.
#[tokio::test]
async fn a_save_cant_name_a_connector_that_isnt_there() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let connector = paired(&pool, "Workshop", "rch_key").await;
    let waiting = pending(&pool, "Garage", "7KQ2-MX9P-4TRD").await;
    let printer = bambu_printer(&app, "X1C").await;
    let me = connections::get(&pool, printer)
        .await
        .unwrap()
        .unwrap()
        .owner_id;
    // The first save takes a direct connection to a connector, with its code.
    let on = |connector: Uuid| SaveConnection {
        enabled: true,
        secret: Some("12345678".into()),
        ..bambu_through(HOST, Some(connector))
    };
    connections::save(&pool, me, printer, on(connector))
        .await
        .unwrap();
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!((c.connector_id, c.enabled), (Some(connector), true));

    // One that hasn't paired is no connector yet, and one nobody has never is.
    for missing in [waiting, Uuid::new_v4()] {
        let refused = connections::save(&pool, me, printer, on(missing)).await;
        let text = refused.unwrap_err().to_string();
        assert!(text.contains(connections::NO_CONNECTOR), "{text}");
        let c = connections::get(&pool, printer).await.unwrap().unwrap();
        assert_eq!((c.connector_id, c.enabled), (Some(connector), true));
    }

    // Removed while a save that names it was on its way.
    assert_eq!(
        connectors::remove(&pool, connector).await.unwrap(),
        vec![printer]
    );
    let refused = connections::save(&pool, me, printer, on(connector)).await;
    assert!(refused.is_err());
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!((c.connector_id, c.enabled), (None, false));
}

#[tokio::test]
async fn connectors_that_can_never_pair_are_swept() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let at = now();
    let kept = paired(&pool, "Workshop", "rch_key").await;
    let waiting = pending(&pool, "Garage", "AAAA-AAAA-AAAA").await;
    let run_out = connectors::create_pending(
        &pool,
        "Shed",
        None,
        &hash_secret("BBBB-BBBB-BBBB"),
        at - Duration::seconds(1),
    )
    .await
    .unwrap();
    // Without a code at all, as after a restore.
    let bare = pending(&pool, "Attic", "CCCC-CCCC-CCCC").await;
    // The same, but a connection points at it: it is left.
    let used = pending(&pool, "Cellar", "DDDD-DDDD-DDDD").await;
    pool.run(
        q("UPDATE helpers SET code_hash = NULL, code_expires_at = NULL WHERE id = $1 OR id = $2")
            .bind(bare)
            .bind(used),
    )
    .await
    .unwrap();
    let printer = bambu_printer(&app, "X1C").await;
    through(&pool, printer, used).await;

    assert_eq!(connectors::sweep_unpaired(&pool, at).await.unwrap(), 2);
    let ids =
        |hs: Vec<rollcall::models::Connector>| hs.into_iter().map(|h| h.id).collect::<Vec<_>>();
    let mut left = ids(connectors::list(&pool).await.unwrap());
    left.sort();
    let mut want = vec![kept, waiting, used];
    want.sort();
    assert_eq!(left, want);
    assert!(!left.contains(&run_out) && !left.contains(&bare));

    // The one still waiting goes when its ten minutes are over.
    let later = at + Duration::minutes(11);
    assert_eq!(connectors::sweep_unpaired(&pool, later).await.unwrap(), 1);
    assert_eq!(connectors::sweep_unpaired(&pool, later).await.unwrap(), 0);
    let left = ids(connectors::list(&pool).await.unwrap());
    assert!(left.contains(&kept) && !left.contains(&waiting));
}

/// A connection that goes through a connector is never dialed directly.
#[tokio::test]
async fn a_connector_connection_is_not_dialed_directly() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let printers = st.printers.clone();
    let app = signed_in(st).await;
    let connector = paired(&pool, "Workshop", "rch_key").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Voron"})),
    )
    .await;
    let printer: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}/connection"),
        Some(json!({"connector_id": null, "kind": "moonraker", "host": format!("127.0.0.1:{port}"), "enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    through(&pool, printer, connector).await;

    let dialed = |wait: u64| {
        let listener = &listener;
        async move {
            tokio::time::timeout(std::time::Duration::from_millis(wait), listener.accept())
                .await
                .is_ok()
        }
    };
    for restart in [false, true] {
        if restart {
            printers.restart_all().await;
        } else {
            printers.reload(printer).await;
        }
        assert!(!dialed(500).await, "restart: {restart}");
        let live = printers.live(printer).await;
        assert_eq!(live.state, rollcall::models::LinkState::Offline);
        assert_eq!(
            live.message.as_deref(),
            Some(rollcall::connect::CONNECTOR_AWAY)
        );
    }

    // Without the connector the same connection is dialed: the check above
    // would have seen it.
    pool.run(
        q("UPDATE printer_connections SET helper_id = NULL WHERE printer_id = $1").bind(printer),
    )
    .await
    .unwrap();
    printers.reload(printer).await;
    assert!(dialed(10_000).await);
    printers.stop(printer).await;
}

// Pairing and the connector routes.

/// What a pairing that fails says, whatever was wrong with the code.
const NO_PAIRING: &str = "That pairing code isn't right, or it has run out. Make a new one in \
                          Rollcall under Settings › Apps and printers.";

/// A request from the address `ip`, with no sign-in of its own.
async fn from_ip(
    app: &Router,
    ip: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let ip: std::net::IpAddr = ip.parse().unwrap();
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(
            ip, 40000,
        )));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Trades `code` for a key, as a connector at `ip` would.
pub(crate) async fn pair(app: &Router, ip: &str, code: &str) -> (StatusCode, HeaderMap, Value) {
    from_ip(
        app,
        ip,
        Method::POST,
        "/connector/pair",
        Some(json!({"code": code, "platform": "linux-x86_64", "version": "0.1.0"})),
    )
    .await
}

/// A pairing code an admin (`app`) just made for a connector called `name`:
/// the connector's id and the code.
pub(crate) async fn new_code(app: &Router, name: &str) -> (String, String) {
    let (status, body) = call(
        app,
        Method::POST,
        "/connectors",
        Some(json!({"name": name})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    (
        body["id"].as_str().unwrap().to_string(),
        body["code"].as_str().unwrap().to_string(),
    )
}

/// A connector that is paired through the API: its id and its key.
pub(crate) async fn paired_connector(
    admin: &Router,
    nobody: &Router,
    name: &str,
) -> (String, String) {
    let (id, code) = new_code(admin, name).await;
    let (status, _, body) = pair(nobody, "203.0.113.200", &code).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    (id, body["key"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn an_admin_makes_a_pairing_code() {
    let pool = test_db().await;
    let app = routes::api(state(pool.clone()));
    let (ada, mel, vic) = super::auth::a3_three_roles(&app).await;
    let make = |who: Option<(header::HeaderName, String)>| {
        let app = app.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/connectors",
                Some(json!({"name": " Workshop "})),
                who,
            )
            .await
        }
    };

    // Only an admin makes one.
    let (status, _, _) = make(None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for who in [&mel, &vic] {
        let (status, _, body) = make(Some(who.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    assert!(connectors::list(&pool).await.unwrap().is_empty());

    let before = now();
    let (status, headers, made) = make(Some(ada.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let id: Uuid = made["id"].as_str().unwrap().parse().unwrap();
    // A code like 7KQ2-MX9P-4TRD, good for ten minutes.
    let code = made["code"].as_str().unwrap();
    let shape =
        regex::Regex::new("^[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}$").unwrap();
    assert!(shape.is_match(code), "{code}");
    let expires: chrono::DateTime<chrono::Utc> =
        made["expires_at"].as_str().unwrap().parse().unwrap();
    let life = expires - before;
    assert!(
        life >= Duration::minutes(10) && life < Duration::minutes(10) + Duration::seconds(30),
        "{life}"
    );
    // Only its hash is kept, and no key yet.
    let (code_hash, key_hash): (Option<Vec<u8>>, Option<Vec<u8>>) = pool
        .one(q("SELECT code_hash, key_hash FROM helpers WHERE id = $1").bind(id))
        .await
        .unwrap();
    assert_eq!(code_hash, rollcall::auth::pairing_code_hash(code));
    assert!(code_hash.is_some());
    assert_eq!(key_hash, None);

    // Listed for the accounts that may use a connector, without the code: a
    // member is one while local network addresses are on for everyone.
    let local_network = |on: bool| {
        let (app, ada) = (app.clone(), ada.clone());
        async move {
            let (status, _, body) = send(
                &app,
                Method::PUT,
                "/admin/settings",
                Some(json!({"local_network_for_all": on})),
                Some(ada),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    local_network(true).await;
    for who in [&ada, &mel] {
        let (status, _, list) =
            send(&app, Method::GET, "/connectors", None, Some(who.clone())).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
        assert_eq!(list[0]["id"], made["id"]);
        assert_eq!(list[0]["name"], "Workshop");
        assert_eq!(list[0]["paired"], false);
        assert_eq!(list[0]["connected"], false);
        let text = list.to_string();
        assert!(
            !text.contains(code) && !text.contains("code") && !text.contains("key"),
            "{text}"
        );
    }
    let (status, _, body) = send(&app, Method::GET, "/connectors", None, Some(vic.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _, _) = send(&app, Method::GET, "/connectors", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // With local network addresses off for everyone else, a member may
    // not use a connector, so it isn't shown them either.
    local_network(false).await;
    let (status, _, body) = send(&app, Method::GET, "/connectors", None, Some(mel.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        body["error"]["message"],
        "Only an admin can connect printers through a Rollcall Connector while local network \
         addresses are off for everyone else."
    );
    let (status, _, _) = send(&app, Method::GET, "/connectors", None, Some(ada.clone())).await;
    assert_eq!(status, StatusCode::OK);

    // A connector needs a name.
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/connectors",
        Some(json!({"name": "  "})),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn a_new_code_sweeps_the_ones_that_ran_out() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (old, _) = new_code(&app, "Never paired").await;
    pool.run(
        q("UPDATE helpers SET code_expires_at = $2 WHERE id = $1")
            .bind(old.parse::<Uuid>().unwrap())
            .bind(now() - Duration::minutes(1)),
    )
    .await
    .unwrap();
    // Listing leaves it out and changes nothing; making the next one
    // drops it.
    let (_, list) = call(&app, Method::GET, "/connectors", None).await;
    assert_eq!(list, json!([]));
    assert_eq!(connectors::list(&pool).await.unwrap().len(), 1);
    let (old, _) = new_code(&app, "Never paired either").await;
    assert_eq!(connectors::list(&pool).await.unwrap().len(), 1);
    pool.run(
        q("UPDATE helpers SET code_expires_at = $2 WHERE id = $1")
            .bind(old.parse::<Uuid>().unwrap())
            .bind(now() - Duration::minutes(1)),
    )
    .await
    .unwrap();
    let (kept, _) = new_code(&app, "Workshop").await;
    let ids: Vec<String> = connectors::list(&pool)
        .await
        .unwrap()
        .iter()
        .map(|h| h.id.to_string())
        .collect();
    assert_eq!(ids, vec![kept]);
}

#[tokio::test]
async fn an_admin_renames_and_removes_a_connector() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, mel, vic) = super::auth::a3_three_roles(&app).await;
    let admin = {
        let token = super::auth::a3_token(&app, &ada, json!({"name": "t", "scope": "full"})).await;
        with_token(st.clone(), token.1.strip_prefix("Bearer ").unwrap())
    };
    let (id, _) = paired_connector(&admin, &app, "Workshop").await;
    let at = format!("/connectors/{id}");

    // Renaming: an admin.
    for who in [&mel, &vic] {
        let (status, _, body) = send(
            &app,
            Method::PATCH,
            &at,
            Some(json!({"name": "Mine now"})),
            Some(who.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) = call(
        &admin,
        Method::PATCH,
        &at,
        Some(json!({"name": " Garage "})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!((&body["id"], &body["name"]), (&json!(id), &json!("Garage")));
    assert_eq!(body["paired"], true);
    let (status, body) = call(&admin, Method::PATCH, &at, Some(json!({"name": ""}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let nothing = format!("/connectors/{}", Uuid::now_v7());
    let (status, _) = call(&admin, Method::PATCH, &nothing, Some(json!({"name": "x"}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Removing: an admin, and the printers that went through it are off.
    let printer = bambu_printer(&admin, "X1C").await;
    through(&pool, printer, id.parse().unwrap()).await;
    for who in [&mel, &vic] {
        let (status, _, body) = send(&app, Method::DELETE, &at, None, Some(who.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) = call(&admin, Method::DELETE, &at, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"disabled": [printer]}));
    let stored = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!((stored.enabled, stored.connector_id), (false, None));
    let (_, list) = call(&admin, Method::GET, "/connectors", None).await;
    assert_eq!(list, json!([]));
    let (status, _) = call(&admin, Method::DELETE, &at, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&admin, Method::DELETE, &nothing, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn pairing_gives_a_key_once() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);
    let (id, code) = new_code(&admin, "Workshop").await;

    // Typed as people type: any case, with or without the dashes.
    let typed = code.to_lowercase().replace('-', " ");
    let (status, headers, body) = from_ip(
        &nobody,
        "203.0.113.1",
        Method::POST,
        "/connector/pair",
        Some(json!({"code": typed, "name": "its own idea of a name",
                    "platform": "linux-x86_64", "version": "0.1.0"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(body["connector_id"], json!(id));
    let key = body["key"].as_str().unwrap();
    let shape = regex::Regex::new("^rch_[0-9a-f]{64}$").unwrap();
    assert!(shape.is_match(key), "{key}");
    assert_eq!(body.as_object().unwrap().len(), 2, "{body}");

    // Only the key's SHA-256 is kept, and the code is gone.
    let (code_hash, key_hash): (Option<Vec<u8>>, Option<Vec<u8>>) = pool
        .one(
            q("SELECT code_hash, key_hash FROM helpers WHERE id = $1")
                .bind(id.parse::<Uuid>().unwrap()),
        )
        .await
        .unwrap();
    assert_eq!(code_hash, None);
    assert_eq!(key_hash, Some(hash_secret(key)));

    // The key is the connector's, and nothing like it is.
    let found = rollcall::auth::connector_key(&pool, key)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id.to_string(), id);
    let other = format!("rch_{}", "0".repeat(64));
    for not_it in [
        other.as_str(),
        key.strip_prefix("rch_").unwrap(),
        &key[..key.len() - 1],
        &format!("{key}0"),
        &key.to_uppercase(),
        &format!("rc_{}", &key[4..]),
        "",
    ] {
        assert!(
            rollcall::auth::connector_key(&pool, not_it)
                .await
                .unwrap()
                .is_none(),
            "{not_it}"
        );
    }

    // Listed as paired, under the name the admin gave it, with what it
    // said it runs on.
    let (_, list) = call(&admin, Method::GET, "/connectors", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["name"], "Workshop");
    assert_eq!(list[0]["paired"], true);
    assert_eq!(list[0]["platform"], "linux-x86_64");
    assert_eq!(list[0]["version"], "0.1.0");
    assert!(!list.to_string().contains("rch_"), "{list}");

    // The code worked once: the second time it is like any wrong one, and
    // the first key stays.
    let (status, _, body) = pair(&nobody, "203.0.113.2", &code).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["message"], NO_PAIRING);
    assert!(
        rollcall::auth::connector_key(&pool, key)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_wrong_or_used_or_expired_code_gets_the_same_answer() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);

    let (_, used) = new_code(&admin, "Used").await;
    let (status, _, _) = pair(&nobody, "203.0.113.1", &used).await;
    assert_eq!(status, StatusCode::OK);
    let (expired_id, expired) = new_code(&admin, "Expired").await;
    pool.run(
        q("UPDATE helpers SET code_expires_at = $2 WHERE id = $1")
            .bind(expired_id.parse::<Uuid>().unwrap())
            .bind(now() - Duration::seconds(1)),
    )
    .await
    .unwrap();
    let (waiting_id, waiting) = new_code(&admin, "Waiting").await;
    // One letter off a code that would work.
    let last = if waiting.ends_with('2') { '3' } else { '2' };
    let near = format!("{}{last}", &waiting[..waiting.len() - 1]);
    let long = "A".repeat(5000);
    // A connector's key is no pairing code.
    let key = format!("rch_{}", "0".repeat(64));

    let mut answers = Vec::new();
    let codes = [
        used.as_str(),
        expired.as_str(),
        near.as_str(),
        "AAAA-BBBB-CCCC",
        "",
        "   ",
        "----",
        long.as_str(),
        key.as_str(),
    ];
    for (n, code) in codes.iter().enumerate() {
        // Each from its own address, so none is held back.
        let (status, headers, body) = pair(&nobody, &format!("198.51.100.{n}"), code).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{code}: {body}");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        answers.push(body);
    }
    assert!(answers.windows(2).all(|w| w[0] == w[1]), "{answers:?}");
    assert_eq!(
        answers[0],
        json!({"error": {"code": "unauthorized", "message": NO_PAIRING}})
    );

    // None of them paired anything (the one that ran out went when the
    // next was made): the one still waiting pairs.
    let listed = connectors::list(&pool).await.unwrap();
    let paired: Vec<(&str, bool)> = listed.iter().map(|h| (h.name.as_str(), h.paired)).collect();
    assert_eq!(paired, vec![("Used", true), ("Waiting", false)]);
    let (status, _, body) = pair(&nobody, "203.0.113.1", &waiting).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector_id"], json!(waiting_id));

    // What a pairing must say is asked for before the code is looked at.
    let (status, _, _) = from_ip(
        &nobody,
        "203.0.113.9",
        Method::POST,
        "/connector/pair",
        Some(json!({"code": "AAAA-BBBB-CCCC"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn wrong_codes_are_rate_limited() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);
    let (id, code) = new_code(&admin, "Workshop").await;
    let guesser = "203.0.113.7";

    // Five wrong codes in ten minutes, and then the address waits.
    for n in 0..5 {
        let (status, _, body) = pair(&nobody, guesser, "AAAA-BBBB-CCCC").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "guess {n}: {body}");
    }
    let (status, headers, body) = pair(&nobody, guesser, "AAAA-BBBB-CCCC").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");
    let wait: u64 = headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=600).contains(&wait), "{wait}");

    // While it waits, the right code doesn't get it in either, and isn't
    // used up: a guess that happens to be right pairs nothing.
    let (status, _, body) = pair(&nobody, guesser, &code).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(!connectors::list(&pool).await.unwrap()[0].paired);

    // Another address isn't held back by it.
    let (status, _, body) = pair(&nobody, "203.0.113.8", &code).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector_id"], json!(id));

    // A pairing that works isn't counted: one address pairs as many
    // connectors as it has codes for, with a wrong code now and then.
    let home = "198.51.100.77";
    for n in 0..4 {
        let (status, _, _) = pair(&nobody, home, "AAAA-BBBB-CCCC").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong {n}");
    }
    for n in 0..8 {
        let (_, code) = new_code(&admin, &format!("Rollcall Connector {n}")).await;
        let (status, _, body) = pair(&nobody, home, &code).await;
        assert_eq!(status, StatusCode::OK, "Rollcall Connector {n}: {body}");
    }
    let (status, _, _) = pair(&nobody, home, "AAAA-BBBB-CCCC").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = pair(&nobody, home, "AAAA-BBBB-CCCC").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

/// Review focus 1: a connector's key is good for the tunnel and nothing else.
#[tokio::test]
async fn a_connector_key_opens_nothing_else() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (id, key) = paired_connector(&admin, &nobody, "Workshop").await;
    // It is a real key.
    assert!(
        rollcall::auth::connector_key(&pool, &key)
            .await
            .unwrap()
            .is_some()
    );
    let (_, waiting) = new_code(&admin, "Waiting").await;

    let connector = format!("/connectors/{id}");
    let asked = [
        (Method::GET, "/spools"),
        (Method::POST, "/spools"),
        (Method::POST, "/mcp"),
        (Method::GET, "/mcp"),
        (Method::GET, "/connectors"),
        (Method::POST, "/connectors"),
        (Method::PATCH, connector.as_str()),
        (Method::DELETE, connector.as_str()),
        (Method::GET, "/events"),
        (Method::GET, "/settings"),
        (Method::GET, "/account/tokens"),
        (Method::POST, "/account/tokens"),
        (Method::GET, "/printer-connections"),
        (Method::GET, "/printer-discovery"),
        (Method::GET, "/admin/backups"),
        (Method::GET, "/users"),
        (Method::GET, "/openapi.json"),
    ];
    // As an API token, as a session cookie under either name, and the same
    // for a pairing code that still waits.
    for secret in [key.as_str(), waiting.as_str()] {
        let ways = [
            (header::AUTHORIZATION, format!("Bearer {secret}")),
            (header::COOKIE, format!("rollcall_session={secret}")),
            (header::COOKIE, format!("__Host-rollcall_session={secret}")),
        ];
        for way in &ways {
            for (method, uri) in &asked {
                let (status, _, body) = send(
                    &nobody,
                    method.clone(),
                    uri,
                    Some(json!({"name": "x"})),
                    Some(way.clone()),
                )
                .await;
                assert_eq!(
                    status,
                    StatusCode::UNAUTHORIZED,
                    "{method} {uri} with {}: {body}",
                    way.0
                );
            }
        }
    }

    // As a Spoolman token, in the address.
    let spoolman = routes::spoolman(st.clone());
    for path in ["/api/v1/info", "/api/v1/spool", "/api/v1/health"] {
        let (status, _, body) =
            send(&spoolman, Method::GET, &format!("/{key}{path}"), None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
    }

    // And it pairs nothing: a key is no code.
    let (status, _, _) = pair(&nobody, "203.0.113.3", &key).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Nothing changed: both connectors are as they were.
    let listed = connectors::list(&pool).await.unwrap();
    let state: Vec<(&str, bool)> = listed.iter().map(|h| (h.name.as_str(), h.paired)).collect();
    assert_eq!(state, vec![("Workshop", true), ("Waiting", false)]);
}

/// Everything logged while a connector is added and paired, at the most
/// detailed level: neither the pairing code nor the key is in it.
#[tokio::test]
async fn the_key_is_not_logged() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);

    #[derive(Clone, Default)]
    struct Kept(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Kept::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let (code, key, id) = {
        let _on = tracing::subscriber::set_default(subscriber);
        let (id, code) = new_code(&admin, "Workshop").await;
        // A wrong one first, which is worth a line.
        let (status, _, _) = pair(&nobody, "203.0.113.1", "AAAA-BBBB-CCCC").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _, body) = pair(&nobody, "203.0.113.1", &code).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let key = body["key"].as_str().unwrap().to_string();
        // Used where it opens nothing.
        let (status, _, _) = send(
            &nobody,
            Method::GET,
            "/spools",
            None,
            Some((header::AUTHORIZATION, format!("Bearer {key}"))),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(&admin, Method::DELETE, &format!("/connectors/{id}"), None).await;
        assert_eq!(status, StatusCode::OK);
        (code, key, id)
    };
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    // Something was logged, the pairing among it.
    assert!(log.contains("pairing code"), "{log}");
    assert!(log.contains(&id), "{log}");
    for secret in [
        code.as_str(),
        &code.replace('-', ""),
        key.as_str(),
        key.strip_prefix("rch_").unwrap(),
        "AAAA-BBBB-CCCC",
        "AAAABBBBCCCC",
    ] {
        assert!(!log.contains(secret), "the log has {secret}");
    }
    assert!(!log.contains("rch_"), "{log}");
}

/// Two connectors that send one code at the same moment: one gets a key, the
/// other the answer any wrong code gets, and only the winner's key is kept.
#[tokio::test]
async fn one_code_pairs_one_connector_however_many_ask() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);
    for round in 0..5 {
        let (id, code) = new_code(&admin, &format!("Workshop {round}")).await;
        let (a, b, c) = tokio::join!(
            pair(&nobody, "203.0.113.1", &code),
            pair(&nobody, "203.0.113.2", &code),
            pair(&nobody, "203.0.113.3", &code),
        );
        let mut won = Vec::new();
        for (status, _, body) in [a, b, c] {
            if status == StatusCode::OK {
                assert_eq!(body["connector_id"], json!(id));
                won.push(body["key"].as_str().unwrap().to_string());
            } else {
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
                assert_eq!(body["error"]["message"], NO_PAIRING);
            }
        }
        assert_eq!(won.len(), 1, "round {round}: {won:?}");
        let key_hash: Option<Vec<u8>> = pool
            .scalar(
                q("SELECT key_hash FROM helpers WHERE id = $1").bind(id.parse::<Uuid>().unwrap()),
            )
            .await
            .unwrap();
        assert_eq!(key_hash, Some(hash_secret(&won[0])));
    }
}

/// A code is one connector's: the database refuses a second connector waiting
/// with the same one, so a trade can never give two connectors one key.
#[tokio::test]
async fn two_connectors_never_wait_with_one_code() {
    let pool = test_db().await;
    let code = hash_secret("one code");
    let expires = now() + Duration::minutes(10);
    connectors::create_pending(&pool, "First", None, &code, expires)
        .await
        .unwrap();
    assert!(
        connectors::create_pending(&pool, "Second", None, &code, expires)
            .await
            .is_err()
    );
    assert_eq!(connectors::list(&pool).await.unwrap().len(), 1);
}

/// What a connector says about itself is shown in Settings, so it is kept
/// the way a found printer's name is: without control characters, and
/// short.
#[tokio::test]
async fn what_a_connector_says_it_is_is_cleaned() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st);
    let (_, code) = new_code(&admin, "Workshop").await;
    let (status, _, body) = from_ip(
        &nobody,
        "203.0.113.1",
        Method::POST,
        "/connector/pair",
        Some(json!({"code": code, "platform": " linux\u{7}\n\u{1b}[31m ",
                    "version": "9".repeat(500)})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = call(&admin, Method::GET, "/connectors", None).await;
    assert_eq!(list[0]["platform"], "linux[31m");
    assert_eq!(list[0]["version"], "9".repeat(64));

    // Nothing to keep is nothing kept, and the connector is paired all the
    // same.
    let (_, code) = new_code(&admin, "Garage").await;
    let (status, _, body) = from_ip(
        &nobody,
        "203.0.113.1",
        Method::POST,
        "/connector/pair",
        Some(json!({"code": code, "platform": "\n", "version": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = call(&admin, Method::GET, "/connectors", None).await;
    assert_eq!(list[1]["paired"], true);
    assert_eq!(
        (&list[1]["platform"], &list[1]["version"]),
        (&Value::Null, &Value::Null)
    );
}

/// The topics of the live updates waiting on `stream`.
async fn topics(stream: &mut Body) -> Vec<String> {
    let mut all = Vec::new();
    while let Some(change) = next_change(stream).await {
        all.push(change["topic"].as_str().unwrap().to_string());
    }
    all.sort();
    all.dedup();
    all
}

/// Connectors are the whole Rollcall's: every account that is shown them
/// hears of a change, whoever made it, and the owner of a printer that a
/// removal turned off hears of that.
#[tokio::test]
async fn everyone_who_sees_the_connectors_hears_of_a_change() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (other_admin, other_id) = as_user_in(st.clone(), "bea").await;
    let (member, member_id) = as_user_in(st.clone(), "mel").await;
    let (viewer, viewer_id) = as_user_in(st.clone(), "vic").await;
    for (id, role) in [
        (&other_id, "admin"),
        (&member_id, "member"),
        (&viewer_id, "viewer"),
    ] {
        let (status, body) = call(
            &admin,
            Method::PUT,
            &format!("/users/{id}"),
            Some(json!({ "role": role })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({"local_network_for_all": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // The member's own printer, which will go through the connector.
    let printer = bambu_printer(&member, "X1C").await;

    let mut bea = open_events(&other_admin).await;
    let mut mel = open_events(&member).await;
    let mut vic = open_events(&viewer).await;
    let connectors_only = vec!["connectors".to_string()];

    // Added.
    let (id, code) = new_code(&admin, "Workshop").await;
    assert_eq!(topics(&mut bea).await, connectors_only);
    assert_eq!(topics(&mut mel).await, connectors_only);
    // Paired, by nobody who is signed in.
    let (status, _, _) = pair(&nobody, "203.0.113.1", &code).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(topics(&mut bea).await, connectors_only);
    assert_eq!(topics(&mut mel).await, connectors_only);
    // Renamed.
    let at = format!("/connectors/{id}");
    let (status, _) = call(&admin, Method::PATCH, &at, Some(json!({"name": "Garage"}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(topics(&mut bea).await, connectors_only);
    assert_eq!(topics(&mut mel).await, connectors_only);
    // Removed: the printer's owner hears that the printer changed too.
    through(&pool, printer, id.parse().unwrap()).await;
    let (status, body) = call(&admin, Method::DELETE, &at, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"disabled": [printer]}));
    assert_eq!(topics(&mut bea).await, connectors_only);
    assert_eq!(
        topics(&mut mel).await,
        vec!["connectors".to_string(), "printers".to_string()]
    );
    // A view-only account isn't shown the connectors, and hears nothing.
    assert_eq!(topics(&mut vic).await, Vec::<String>::new());
}

/// An admin's token without full access acts as a member. Where a member
/// may not use a connector, it is told about the token, not about admins.
#[tokio::test]
async fn an_admins_narrower_token_is_told_it_is_the_token() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, mel, _) = super::auth::a3_three_roles(&app).await;
    let (status, _, _) = send(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({"local_network_for_all": false})),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for scope in ["read", "write"] {
        let token = super::auth::a3_token(&app, &ada, json!({"name": scope, "scope": scope})).await;
        let (status, _, body) = send(&app, Method::GET, "/connectors", None, Some(token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "token_scope");
        assert_eq!(
            body["error"]["message"],
            "This token can't manage Rollcall Connectors. Use a full-access token or sign in."
        );
    }
    let full = super::auth::a3_token(&app, &ada, json!({"name": "full", "scope": "full"})).await;
    let (status, _, _) = send(&app, Method::GET, "/connectors", None, Some(full)).await;
    assert_eq!(status, StatusCode::OK);
    // A member's own token is a member.
    let token = super::auth::a3_token(&app, &mel, json!({"name": "mine", "scope": "full"})).await;
    let (status, _, body) = send(&app, Method::GET, "/connectors", None, Some(token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
}

/// The whole server, as it is served: the request log (its span has each
/// address at Debug) and the layers around the API, at the most detailed
/// level. Neither the pairing code nor the key is in what it logs, and a
/// key put in an address, where it doesn't belong, isn't either.
#[tokio::test]
async fn the_key_is_not_logged_by_the_whole_server() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let _ = signed_in(st.clone()).await;
    let secret = rollcall::auth::new_secret();
    let tester = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap();
    rollcall::repo::accounts::create_token(&pool, tester.id, "log", &hash_secret(&secret))
        .await
        .unwrap();
    let config = rollcall::config::Config {
        setup_code_path: None,
        status_path: None,
        database_url: String::new(),
        database_max_connections: None,
        bind_addr: String::new(),
        static_dir: None,
        cors_origin: None,
        trusted_proxies: Default::default(),
        base_path: "/rollcall".into(),
        public_url: None,
        update_check: false,
        hosted: false,
        exchange_rates_url: rollcall::repo::rates::DEFAULT_URL.into(),
        frame_ancestors: rollcall::config::DEFAULT_FRAME_ANCESTORS.into(),
        scraper: ScraperConfig::default(),
        llm: None,
        upload_dir: test_upload_dir(),
        backup_dir: test_upload_dir(),
        library_dir: test_upload_dir().join("library"),
        catalog: Default::default(),
        ocr: Default::default(),
    };
    let server = routes::router(st, &config, None);
    let admin = (header::AUTHORIZATION, format!("Bearer {secret}"));
    // A request as it arrives: from an address, with these headers.
    let ask = |method: Method,
               uri: String,
               body: Option<Value>,
               headers: Vec<(header::HeaderName, String)>| {
        let server = server.clone();
        async move {
            let mut req = Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json");
            for (name, value) in headers {
                req = req.header(name, value);
            }
            let mut req = req
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap();
            let from: std::net::SocketAddr = "203.0.113.1:40000".parse().unwrap();
            req.extensions_mut()
                .insert(axum::extract::ConnectInfo(from));
            let resp = server.oneshot(req).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };

    #[derive(Clone, Default)]
    struct Kept(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Kept::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let (code, key) = {
        let _on = tracing::subscriber::set_default(subscriber);
        let (status, made) = ask(
            Method::POST,
            "/rollcall/api/connectors".into(),
            Some(json!({"name": "Workshop"})),
            vec![admin.clone()],
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        let code = made["code"].as_str().unwrap().to_string();
        let pairing = |code: &str| json!({"code": code, "platform": "linux", "version": "0.1.0"});
        let (status, _) = ask(
            Method::POST,
            "/rollcall/api/connector/pair".into(),
            Some(pairing("AAAA-BBBB-CCCC")),
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, body) = ask(
            Method::POST,
            "/rollcall/api/connector/pair".into(),
            Some(pairing(&code)),
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let key = body["key"].as_str().unwrap().to_string();

        // The key where it opens nothing: as a token, as a cookie, as a
        // Spoolman token, and in addresses and a query, where it never
        // belongs. One of them is a request another site's page sent,
        // which is refused with its address in the log.
        let bearer = (header::AUTHORIZATION, format!("Bearer {key}"));
        let cookie = (header::COOKIE, format!("rollcall_session={key}"));
        let cross_site = (header::ORIGIN, "https://elsewhere.example".to_string());
        for (method, uri, headers, want) in [
            (
                Method::GET,
                "/rollcall/api/spools".to_string(),
                vec![bearer.clone()],
                StatusCode::UNAUTHORIZED,
            ),
            (
                Method::GET,
                "/rollcall/api/spools".to_string(),
                vec![cookie.clone()],
                StatusCode::UNAUTHORIZED,
            ),
            (
                Method::GET,
                format!("/rollcall/spoolman/{key}/api/v1/info"),
                vec![],
                StatusCode::UNAUTHORIZED,
            ),
            (
                Method::GET,
                format!("/rollcall/api/connector/tunnel/{key}"),
                vec![],
                StatusCode::NOT_FOUND,
            ),
            (
                Method::GET,
                format!("/rollcall/api/spools?key={key}"),
                vec![],
                StatusCode::UNAUTHORIZED,
            ),
            (
                Method::POST,
                format!("/rollcall/api/connector/{key}?k={key}"),
                vec![cross_site, cookie],
                StatusCode::FORBIDDEN,
            ),
        ] {
            let (status, body) = ask(method.clone(), uri.clone(), None, headers).await;
            assert_eq!(status, want, "{method} {uri}: {body}");
        }
        (code, key)
    };
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    // The request log was on, with its addresses, and the refusal is in it.
    assert!(log.contains("/rollcall/api/connector/pair"), "{log}");
    assert!(log.contains("/rollcall/spoolman/…/api/v1/info"), "{log}");
    assert!(
        log.contains("refused a request from another site's page"),
        "{log}"
    );
    assert!(log.contains("pairing code"), "{log}");
    for secret in [
        code.as_str(),
        &code.replace('-', ""),
        key.as_str(),
        key.strip_prefix("rch_").unwrap(),
        "AAAA-BBBB-CCCC",
        "AAAABBBBCCCC",
    ] {
        assert!(!log.contains(secret), "the log has {secret}");
    }
    assert!(!log.contains("rch_"), "{log}");
}
