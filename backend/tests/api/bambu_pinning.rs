//! Bambu Lab certificate pinning: the pin kept with a printer's connection.

use super::*;
use rollcall::repo::connections;
use uuid::Uuid;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const HOST: &str = "192.168.1.50";

async fn put(app: &Router, printer: Uuid, body: Value) {
    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/printers/{printer}/connection"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A printer with a Bambu Lab connection saved, turned off so nothing dials.
async fn bambu_printer(app: &Router) -> Uuid {
    let (_, printer) = call(app, Method::POST, "/printers", Some(json!({"name": "X1C"}))).await;
    let id: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    put(
        app,
        id,
        json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01S00A",
               "secret": "12345678", "enabled": false}),
    )
    .await;
    id
}

/// The pin and the refused key as stored.
async fn keys(pool: &Db, printer: Uuid) -> (Option<String>, Option<String>) {
    let c = connections::get(pool, printer).await.unwrap().unwrap();
    (c.cert_pin, c.cert_seen)
}

fn some(s: &str) -> Option<String> {
    Some(s.to_string())
}

#[tokio::test]
async fn a_pin_is_learned_once() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    assert_eq!(connections::cert_pin(&pool, printer).await.unwrap(), None);
    assert!(
        connections::learn_pin(&pool, printer, HOST, "01S00A", A)
            .await
            .unwrap()
    );
    assert!(
        !connections::learn_pin(&pool, printer, HOST, "01S00A", B)
            .await
            .unwrap()
    );
    assert_eq!(
        connections::cert_pin(&pool, printer).await.unwrap(),
        some(A)
    );
    assert_eq!(keys(&pool, printer).await, (some(A), None));
    // A printer with no connection has no pin.
    assert_eq!(
        connections::cert_pin(&pool, Uuid::new_v4()).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn a_pin_is_not_learned_for_an_old_address() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    assert!(
        !connections::learn_pin(&pool, printer, "192.168.1.51", "01S00A", A)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (None, None));
}

#[tokio::test]
async fn a_pin_is_not_learned_for_an_old_serial() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    // Another printer at the same address: a session opened for the one
    // before it has that one's key.
    assert!(
        !connections::learn_pin(&pool, printer, HOST, "01S00B", A)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (None, None));
    assert!(
        connections::learn_pin(&pool, printer, HOST, "01S00A", B)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (some(B), None));
}

#[tokio::test]
async fn a_refused_key_is_noted_once() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    let note = |host: &'static str, key: &'static str| {
        let pool = pool.clone();
        async move {
            connections::note_refused(&pool, printer, host, key)
                .await
                .unwrap()
        }
    };
    // Without a pin there's nothing to refuse.
    assert!(!note(HOST, B).await);
    assert_eq!(keys(&pool, printer).await, (None, None));

    assert!(
        connections::learn_pin(&pool, printer, HOST, "01S00A", A)
            .await
            .unwrap()
    );
    // Not for an address the connection has moved from.
    assert!(!note("192.168.1.51", B).await);
    assert_eq!(keys(&pool, printer).await, (some(A), None));
    // The pin itself isn't a refused key.
    assert!(!note(HOST, A).await);
    assert_eq!(keys(&pool, printer).await, (some(A), None));
    assert!(note(HOST, B).await);
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    // The same key again writes nothing.
    assert!(!note(HOST, B).await);
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    // Another key replaces the one noted.
    assert!(note(HOST, C).await);
    assert_eq!(keys(&pool, printer).await, (some(A), some(C)));
    // And a refused key never becomes the pin by itself.
    assert!(
        !connections::learn_pin(&pool, printer, HOST, "01S00A", C)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (some(A), some(C)));
}

/// The real printer is back: the key refused in between is forgotten, so
/// it can't be trusted weeks later.
#[tokio::test]
async fn a_refused_key_is_forgotten_when_the_pinned_one_is_back() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    // Not for an address the connection has moved from.
    connections::clear_seen(&pool, printer, "192.168.1.51")
        .await
        .unwrap();
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    connections::clear_seen(&pool, printer, HOST).await.unwrap();
    assert_eq!(keys(&pool, printer).await, (some(A), None));
    assert!(!connections::trust_seen(&pool, printer, B).await.unwrap());
    // With nothing noted it does nothing.
    connections::clear_seen(&pool, printer, HOST).await.unwrap();
    assert_eq!(keys(&pool, printer).await, (some(A), None));
}

/// Only a Bambu Lab connection has a pin: a Bambu session that ends its
/// handshake after the connection became another kind leaves nothing.
#[tokio::test]
async fn only_a_bambu_connection_learns_or_notes_a_key() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "moonraker", "host": HOST, "enabled": false}),
    )
    .await;
    assert!(
        !connections::learn_pin(&pool, printer, HOST, "01S00A", A)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (None, None));

    // A pin on a row that isn't Bambu's can't come from Rollcall; put there
    // by hand, it still takes no refused key.
    pool.run(
        rollcall::db::q("UPDATE printer_connections SET cert_pin = $2 WHERE printer_id = $1")
            .bind(printer)
            .bind(A),
    )
    .await
    .unwrap();
    assert!(
        !connections::note_refused(&pool, printer, HOST, B)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (some(A), None));
}

#[tokio::test]
async fn trusting_takes_only_the_key_seen() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    assert!(
        connections::learn_pin(&pool, printer, HOST, "01S00A", A)
            .await
            .unwrap()
    );
    // Nothing was refused yet.
    assert!(!connections::trust_seen(&pool, printer, B).await.unwrap());
    assert!(
        connections::note_refused(&pool, printer, HOST, B)
            .await
            .unwrap()
    );
    assert!(!connections::trust_seen(&pool, printer, C).await.unwrap());
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    assert!(connections::trust_seen(&pool, printer, B).await.unwrap());
    assert_eq!(keys(&pool, printer).await, (some(B), None));
    // Once only.
    assert!(!connections::trust_seen(&pool, printer, B).await.unwrap());
    assert_eq!(keys(&pool, printer).await, (some(B), None));
}

/// A printer with a pin and a refused key on record.
async fn pinned(pool: &Db, app: &Router) -> Uuid {
    let printer = bambu_printer(app).await;
    assert!(
        connections::learn_pin(pool, printer, HOST, "01S00A", A)
            .await
            .unwrap()
    );
    assert!(
        connections::note_refused(pool, printer, HOST, B)
            .await
            .unwrap()
    );
    assert_eq!(keys(pool, printer).await, (some(A), some(B)));
    printer
}

#[tokio::test]
async fn saving_a_new_access_code_keeps_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    // The address as typed: its case and the spaces around it don't count.
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": format!(" {HOST} "), "serial": " 01S00A ",
               "secret": "87654321", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    // And with nothing changed at all.
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01S00A", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

/// A host name is the same address in any case.
#[tokio::test]
async fn saving_the_address_in_another_case_keeps_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": "Printer.local", "serial": "01S00A",
               "secret": "12345678", "enabled": false}),
    )
    .await;
    assert!(
        connections::learn_pin(&pool, printer, "Printer.local", "01S00A", A)
            .await
            .unwrap()
    );
    assert!(
        connections::note_refused(&pool, printer, "Printer.local", B)
            .await
            .unwrap()
    );
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": "printer.local", "serial": "01S00A", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

/// A serial number is compared as it is written: in another case it is
/// taken for another printer, and the pin is learned again.
#[tokio::test]
async fn saving_the_serial_in_another_case_clears_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01s00a", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (None, None));
}

#[tokio::test]
async fn saving_a_new_address_clears_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": "192.168.1.51", "serial": "01S00A",
               "secret": "12345678", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (None, None));
}

#[tokio::test]
async fn saving_a_new_serial_clears_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "bambu", "host": HOST, "serial": "01S00B", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (None, None));
}

#[tokio::test]
async fn saving_another_kind_clears_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "moonraker", "host": HOST, "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (None, None));
}

/// A restore that forgot the pin would trust whatever answers first at the
/// printer's address, so the pin and a refused key come back from a backup.
#[tokio::test]
async fn the_pin_comes_back_from_a_backup() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let (uploads, backups) = (test_upload_dir(), test_upload_dir());
    st.uploads = Arc::new(uploads.clone());
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;
    let printer = pinned(&pool, &app).await;
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();

    // Since the backup: the refused key was trusted.
    assert!(connections::trust_seen(&pool, printer, B).await.unwrap());
    assert_eq!(keys(&pool, printer).await, (some(B), None));
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

// The follower, against a simulated printer.

const LOCAL: &str = "127.0.0.1";
const CHANGED: &str = "The printer's certificate has changed. If the printer was reset or its \
                       mainboard replaced, trust the new certificate in its connection settings. \
                       If not, something on your network may be pretending to be the printer.";

const FILE_CHANGED: &str = "The printer's file server showed a different certificate than the one \
                            Rollcall trusts, so the print file wasn't read.";

type LiveState = Arc<tokio::sync::RwLock<rollcall::models::Live>>;

/// A printer with a Bambu Lab connection saved at this machine's own
/// address, turned off: the test runs the connection itself, on the
/// simulated printer's ports.
async fn local_printer(app: &Router) -> Uuid {
    let (_, printer) = call(app, Method::POST, "/printers", Some(json!({"name": "X1C"}))).await;
    let id: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    put(
        app,
        id,
        json!({"connector_id": null, "kind": "bambu", "host": LOCAL, "serial": "01S00A",
               "secret": "12345678", "enabled": false}),
    )
    .await;
    id
}

fn target(sim: &sim_bambu::Printer) -> rollcall::connect::bambu::Target {
    rollcall::connect::bambu::Target {
        host: LOCAL.into(),
        serial: "01S00A".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: rollcall::net::Reach::Anywhere.into(),
    }
}

/// Follows the simulated printer as `printer`.
async fn follow(
    pool: &Db,
    printer: Uuid,
    sim: &sim_bambu::Printer,
) -> (LiveState, tokio::task::JoinHandle<()>) {
    let owner = rollcall::repo::accounts::find_by_username(pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let live = LiveState::default();
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer,
        owner,
        target(sim),
        live.clone(),
    ));
    (live, task)
}

async fn until_state(live: &LiveState, state: rollcall::models::LinkState) {
    until(&format!("the printer to be {state:?}"), || async {
        live.read().await.state == state
    })
    .await;
}

fn count(n: &std::sync::atomic::AtomicUsize) -> usize {
    n.load(std::sync::atomic::Ordering::SeqCst)
}

#[tokio::test]
async fn a_bambu_printer_is_pinned_on_first_connection() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    let key = rcgen::KeyPair::generate().unwrap();
    let sim = sim_bambu::start_with("01S00A", "12345678", Default::default(), &key, &key).await;
    assert_eq!(sim.pin, sim_bambu::pin_of(&key));
    assert_eq!(sim.pin.len(), 64);
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Online).await;
    assert_eq!(keys(&pool, printer).await, (some(&sim.pin), None));
    assert_eq!(count(&sim.connects), 1);
    task.abort();
}

#[tokio::test]
async fn a_bambu_printer_with_another_key_is_refused() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    assert!(
        connections::learn_pin(&pool, printer, LOCAL, "01S00A", A)
            .await
            .unwrap()
    );
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Offline).await;
    assert_eq!(live.read().await.message.as_deref(), Some(CHANGED));
    // It was stopped inside the handshake: the access code never left.
    assert_eq!(count(&sim.dials), 1);
    assert_eq!(count(&sim.connects), 0);
    assert_eq!(keys(&pool, printer).await, (some(A), some(&sim.pin)));
    task.abort();
}

/// The connection is tried again after about five seconds. The second
/// refusal leaves the row as the first made it: the store writes a refused
/// key only when it isn't the one already noted (`a_refused_key_is_noted_once`).
#[tokio::test]
async fn a_refused_key_is_noted_once_across_retries() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    assert!(
        connections::learn_pin(&pool, printer, LOCAL, "01S00A", A)
            .await
            .unwrap()
    );
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Offline).await;
    let row = || async {
        let c = connections::get(&pool, printer).await.unwrap().unwrap();
        format!("{c:?}")
    };
    let first = row().await;
    assert_eq!(keys(&pool, printer).await, (some(A), some(&sim.pin)));
    // The card reads "Connecting" from before the second try until it's
    // refused too, and the key is noted before that.
    for _ in 0..80 {
        if count(&sim.dials) >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(count(&sim.dials), 2, "the connection wasn't tried again");
    until_state(&live, rollcall::models::LinkState::Offline).await;
    assert_eq!(live.read().await.message.as_deref(), Some(CHANGED));
    assert_eq!(row().await, first);
    assert_eq!(count(&sim.connects), 0);
    task.abort();
}

/// The pinned printer answers again: the key refused meanwhile is dropped.
#[tokio::test]
async fn a_refused_key_is_forgotten_when_the_follower_meets_the_pinned_one() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    assert!(
        connections::learn_pin(&pool, printer, LOCAL, "01S00A", &sim.pin)
            .await
            .unwrap()
    );
    assert!(
        connections::note_refused(&pool, printer, LOCAL, B)
            .await
            .unwrap()
    );
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Online).await;
    assert_eq!(keys(&pool, printer).await, (some(&sim.pin), None));
    task.abort();
}

/// The key is learned from MQTT; the FTPS port then shows another, as
/// something answering in the printer's place would. Its file isn't read.
#[tokio::test]
async fn ftps_meets_the_same_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}/slots/2"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let mut files = std::collections::HashMap::new();
    files.insert(
        "/cache/Benchy.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "12.5"),
    );
    let (real, other) = (
        rcgen::KeyPair::generate().unwrap(),
        rcgen::KeyPair::generate().unwrap(),
    );
    let sim = sim_bambu::start_with("01S00A", "12345678", files, &real, &other).await;
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Online).await;
    assert_eq!(keys(&pool, printer).await, (some(&sim.pin), None));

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
    // The print is logged all the same, waiting for its grams: none came
    // from the file.
    let prints = || async { call(&app, Method::GET, "/prints", None).await.1 };
    until("the print", || async {
        prints().await[0]["slots"][0]["status"] == "pending"
    })
    .await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["name"], "Benchy");
    assert!(list[0]["slots"][0]["grams"].is_null(), "{list}");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(900.0));
    // The card says why, and stays online: the connection the pin holds is
    // up. The other key is no key to trust, so it isn't kept.
    until("the card to say why", || async {
        live.read().await.message.as_deref() == Some(FILE_CHANGED)
    })
    .await;
    assert_eq!(live.read().await.state, rollcall::models::LinkState::Online);
    assert_eq!(keys(&pool, printer).await, (some(&sim.pin), None));
    // It was stopped inside the handshake: the access code never left.
    assert_eq!(count(&sim.logins), 0);
    task.abort();

    // Why the file wasn't read: under the pin, the FTPS handshake is
    // refused as a changed certificate.
    let pin = rollcall::connect::tls::Pin::new(some(&sim.pin));
    let config = rollcall::connect::tls::pinned_config(&pin);
    let e = rollcall::connect::bambu::fetch_print(config, &target(&sim), "Benchy", None)
        .await
        .unwrap_err();
    assert!(rollcall::connect::tls::is_cert_changed(&e), "{e}");
    assert_eq!(pin.seen(), some(&sim_bambu::pin_of(&other)));
    assert_eq!(pin.expected(), some(&sim.pin));
    assert_eq!(count(&sim.logins), 0);
}

// Trusting a new certificate.

const CHANGED_AGAIN: &str =
    "The printer's certificate changed again. Look at the new one before trusting it.";

/// A new account with `role`, made by an admin.
async fn account(pool: &Db, username: &str, role: rollcall::models::Role) -> Uuid {
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    rollcall::repo::accounts::create_user_as(pool, username, &hash, true, role)
        .await
        .unwrap()
        .id
}

/// The API as `user`, through a new API token of this scope.
async fn api_as(pool: &Db, user: Uuid, scope: rollcall::models::TokenScope) -> Router {
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token_with(
        pool,
        user,
        "tests",
        &rollcall::auth::hash_secret(&secret),
        scope,
        None,
    )
    .await
    .unwrap();
    with_token(state(pool.clone()), &secret)
}

/// The admin's API, and a Member's with a printer of theirs that has a pin
/// and a refused key on record.
async fn a_members_printer(pool: &Db) -> (Router, Router, Uuid, Uuid) {
    let admin = app(pool.clone()).await;
    // A member's printer is at a local address.
    rollcall::repo::accounts::set_local_network_for_all(pool, true)
        .await
        .unwrap();
    let ada = account(pool, "ada", rollcall::models::Role::Member).await;
    let member = api_as(pool, ada, rollcall::models::TokenScope::Full).await;
    let printer = pinned(pool, &member).await;
    (admin, member, ada, printer)
}

async fn trust(app: &Router, printer: Uuid, key: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/printers/{printer}/connection/trust-certificate"),
        Some(json!({ "certificate": key })),
    )
    .await
}

#[tokio::test]
async fn the_connection_shows_its_certificates() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = pinned(&pool, &app).await;
    let (_, klipper) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Voron"})),
    )
    .await;
    let klipper: Uuid = klipper["id"].as_str().unwrap().parse().unwrap();
    put(
        &app,
        klipper,
        json!({"connector_id": null, "kind": "moonraker", "host": "192.168.1.60", "enabled": false}),
    )
    .await;
    // Keys on a row that isn't Bambu's can't come from Rollcall; put there
    // by hand, they still aren't shown.
    pool.run(
        rollcall::db::q(
            "UPDATE printer_connections SET cert_pin = $2, cert_seen = $3 WHERE printer_id = $1",
        )
        .bind(klipper)
        .bind(A)
        .bind(B),
    )
    .await
    .unwrap();

    let (status, list) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let of = |id: Uuid| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|c| c["printer_id"] == id.to_string())
            .unwrap()
            .clone()
    };
    let bambu = of(printer);
    assert_eq!(bambu["certificate"], A, "{bambu}");
    assert_eq!(bambu["new_certificate"], B, "{bambu}");
    let other = of(klipper);
    let fields = other.as_object().unwrap();
    assert_eq!(fields.get("certificate"), Some(&Value::Null), "{other}");
    assert_eq!(fields.get("new_certificate"), Some(&Value::Null), "{other}");
}

#[tokio::test]
async fn the_owner_trusts_the_new_certificate() {
    let pool = test_db().await;
    let (_, member, _, printer) = a_members_printer(&pool).await;
    let (status, body) = trust(&member, printer, B).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["printer_id"], printer.to_string(), "{body}");
    assert_eq!(body["certificate"], B, "{body}");
    assert!(body["new_certificate"].is_null(), "{body}");
    assert_eq!(keys(&pool, printer).await, (some(B), None));
    // Once only: nothing is refused now.
    let (status, body) = trust(&member, printer, B).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn an_admin_trusts_another_members_certificate() {
    let pool = test_db().await;
    let (admin, _, _, printer) = a_members_printer(&pool).await;
    let (status, body) = trust(&admin, printer, B).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["certificate"], B, "{body}");
    assert!(body["new_certificate"].is_null(), "{body}");
    assert_eq!(keys(&pool, printer).await, (some(B), None));
}

#[tokio::test]
async fn another_member_cannot_trust() {
    let pool = test_db().await;
    let (_, _, _, printer) = a_members_printer(&pool).await;
    let bob = account(&pool, "bob", rollcall::models::Role::Member).await;
    let other = api_as(&pool, bob, rollcall::models::TokenScope::Full).await;
    let (status, body) = trust(&other, printer, B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    // As for a printer there isn't.
    let (_, none) = trust(&other, Uuid::new_v4(), B).await;
    assert_eq!(body, none);
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

/// An admin's token with write access is a member's: it does nothing that
/// needs an admin.
#[tokio::test]
async fn an_admins_write_token_cannot_trust_for_another() {
    let pool = test_db().await;
    let (_, _, _, printer) = a_members_printer(&pool).await;
    let admin = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let writes = api_as(&pool, admin, rollcall::models::TokenScope::Write).await;
    let (status, body) = trust(&writes, printer, B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

#[tokio::test]
async fn a_read_only_token_cannot_trust() {
    let pool = test_db().await;
    let (_, _, ada, printer) = a_members_printer(&pool).await;
    let reads = api_as(&pool, ada, rollcall::models::TokenScope::Read).await;
    let (status, body) = trust(&reads, printer, B).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "token_scope", "{body}");
    // The same refusal as on another route that writes.
    let (other, _) = call(
        &reads,
        Method::DELETE,
        &format!("/printers/{printer}/connection"),
        None,
    )
    .await;
    assert_eq!(status, other);
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));

    // Nor the owner, once the account is view only.
    pool.run(
        rollcall::db::q("UPDATE users SET role = 'viewer', is_admin = $2 WHERE id = $1")
            .bind(ada)
            .bind(false),
    )
    .await
    .unwrap();
    let views = api_as(&pool, ada, rollcall::models::TokenScope::Full).await;
    let (status, body) = trust(&views, printer, B).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "view_only", "{body}");
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

#[tokio::test]
async fn trusting_a_key_not_seen_is_a_conflict() {
    let pool = test_db().await;
    let (_, member, _, printer) = a_members_printer(&pool).await;
    // The printer showed B; the request names another key.
    let (status, body) = trust(&member, printer, C).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["message"], CHANGED_AGAIN, "{body}");
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));

    // With nothing refused.
    connections::clear_seen(&pool, printer, HOST).await.unwrap();
    for key in [A, B] {
        let (status, body) = trust(&member, printer, key).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"]["message"], CHANGED_AGAIN, "{body}");
    }
    assert_eq!(keys(&pool, printer).await, (some(A), None));
}

/// A printer with no connection has no certificate to trust.
#[tokio::test]
async fn trusting_needs_a_connection() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let (status, body) = trust(&app, printer, B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    // Not the answer for a printer there isn't, which an admin gets in the
    // words anyone does.
    let (status, none) = trust(&app, Uuid::new_v4(), B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{none}");
    assert_ne!(body, none);
    rollcall::repo::accounts::set_local_network_for_all(&pool, true)
        .await
        .unwrap();
    let bob = account(&pool, "bob", rollcall::models::Role::Member).await;
    let member = api_as(&pool, bob, rollcall::models::TokenScope::Full).await;
    let (status, theirs) = trust(&member, Uuid::new_v4(), B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{theirs}");
    assert_eq!(none, theirs);
    // And a member's own printer with no connection reads as the admin's.
    let (_, own) = call(
        &member,
        Method::POST,
        "/printers",
        Some(json!({"name": "A1"})),
    )
    .await;
    let own: Uuid = own["id"].as_str().unwrap().parse().unwrap();
    let (status, theirs) = trust(&member, own, B).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{theirs}");
    assert_eq!(body, theirs);
}

/// A key on a row that isn't Bambu's can't come from Rollcall; put there by
/// hand, it still isn't trusted.
#[tokio::test]
async fn only_a_bambu_connection_trusts_a_key() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = bambu_printer(&app).await;
    put(
        &app,
        printer,
        json!({"connector_id": null, "kind": "moonraker", "host": HOST, "enabled": false}),
    )
    .await;
    pool.run(
        rollcall::db::q(
            "UPDATE printer_connections SET cert_pin = $2, cert_seen = $3 WHERE printer_id = $1",
        )
        .bind(printer)
        .bind(A)
        .bind(B),
    )
    .await
    .unwrap();
    assert!(!connections::trust_seen(&pool, printer, B).await.unwrap());
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    let (status, body) = trust(&app, printer, B).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
}

/// The printer was reset: refused, then trusted, and the connection
/// comes up under the new key on its next try.
#[tokio::test]
async fn a_trusted_certificate_lets_the_printer_back_in() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let printer = local_printer(&app).await;
    assert!(
        connections::learn_pin(&pool, printer, LOCAL, "01S00A", A)
            .await
            .unwrap()
    );
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let (live, task) = follow(&pool, printer, &sim).await;
    until_state(&live, rollcall::models::LinkState::Offline).await;
    assert_eq!(live.read().await.message.as_deref(), Some(CHANGED));
    assert_eq!(count(&sim.connects), 0);

    let (_, list) = call(&app, Method::GET, "/printer-connections", None).await;
    let new = list[0]["new_certificate"].as_str().unwrap().to_string();
    assert_eq!(new, sim.pin);
    let (status, body) = trust(&app, printer, &new).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["certificate"], sim.pin, "{body}");

    until_state(&live, rollcall::models::LinkState::Online).await;
    assert_eq!(keys(&pool, printer).await, (some(&sim.pin), None));
    assert_eq!(count(&sim.connects), 1);
    task.abort();
}
