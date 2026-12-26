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
