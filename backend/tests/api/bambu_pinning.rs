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
        json!({"kind": "bambu", "host": HOST, "serial": "01S00A",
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
        connections::learn_pin(&pool, printer, HOST, A)
            .await
            .unwrap()
    );
    assert!(
        !connections::learn_pin(&pool, printer, HOST, B)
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
        !connections::learn_pin(&pool, printer, "192.168.1.51", A)
            .await
            .unwrap()
    );
    assert_eq!(keys(&pool, printer).await, (None, None));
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
        connections::learn_pin(&pool, printer, HOST, A)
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
        !connections::learn_pin(&pool, printer, HOST, C)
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
        json!({"kind": "moonraker", "host": HOST, "enabled": false}),
    )
    .await;
    assert!(
        !connections::learn_pin(&pool, printer, HOST, A)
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
        connections::learn_pin(&pool, printer, HOST, A)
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
        connections::learn_pin(pool, printer, HOST, A)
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
        json!({"kind": "bambu", "host": format!(" {HOST} "), "serial": " 01S00A ",
               "secret": "87654321", "enabled": false}),
    )
    .await;
    assert_eq!(keys(&pool, printer).await, (some(A), some(B)));
    // And with nothing changed at all.
    put(
        &app,
        printer,
        json!({"kind": "bambu", "host": HOST, "serial": "01S00A", "enabled": false}),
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
        json!({"kind": "bambu", "host": "Printer.local", "serial": "01S00A",
               "secret": "12345678", "enabled": false}),
    )
    .await;
    assert!(
        connections::learn_pin(&pool, printer, "Printer.local", A)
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
        json!({"kind": "bambu", "host": "printer.local", "serial": "01S00A", "enabled": false}),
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
        json!({"kind": "bambu", "host": HOST, "serial": "01s00a", "enabled": false}),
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
        json!({"kind": "bambu", "host": "192.168.1.51", "serial": "01S00A",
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
        json!({"kind": "bambu", "host": HOST, "serial": "01S00B", "enabled": false}),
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
        json!({"kind": "moonraker", "host": HOST, "enabled": false}),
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
