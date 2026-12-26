//! Helpers in the database: pairing codes, the helper a printer's
//! connection goes through, and backups.

use super::*;
use chrono::Duration;
use rollcall::auth::hash_secret;
use rollcall::db::{now, q};
use rollcall::models::{ConnectionKind, SaveConnection};
use rollcall::repo::connections::HelperChange;
use rollcall::repo::{connections, helpers};
use uuid::Uuid;

const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HOST: &str = "192.168.1.50";

/// A helper waiting to be paired with `code`, good for ten minutes.
async fn pending(pool: &Db, name: &str, code: &str) -> Uuid {
    helpers::create_pending(
        pool,
        name,
        None,
        &hash_secret(code),
        now() + Duration::minutes(10),
    )
    .await
    .unwrap()
}

/// A paired helper whose key is `key`.
async fn paired(pool: &Db, name: &str, key: &str) -> Uuid {
    let code = format!("code for {name}");
    let id = pending(pool, name, &code).await;
    let got = helpers::redeem(pool, &hash_secret(&code), now(), &hash_secret(key))
        .await
        .unwrap();
    assert_eq!(got, Some(id));
    id
}

/// A printer with a Bambu Lab connection saved, turned off so nothing dials.
async fn bambu_printer(app: &Router, name: &str) -> Uuid {
    let (_, printer) = call(app, Method::POST, "/printers", Some(json!({"name": name}))).await;
    let id: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/printers/{id}/connection"),
        Some(json!({"kind": "bambu", "host": HOST, "serial": "01S00A",
                    "secret": "12345678", "enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    id
}

/// Turns the printer's connection on and sends it through `helper`, as
/// stored (no route does it yet).
async fn through(pool: &Db, printer: Uuid, helper: Uuid) {
    pool.run(
        q("UPDATE printer_connections SET enabled = $2, helper_id = $3 WHERE printer_id = $1")
            .bind(printer)
            .bind(true)
            .bind(helper),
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
    }
}

#[tokio::test]
async fn a_code_redeems_once() {
    let pool = test_db().await;
    let id = pending(&pool, "Workshop", "7KQ2-MX9P-4TRD").await;
    let code = hash_secret("7KQ2-MX9P-4TRD");

    // Waiting: listed, not paired, and no key finds it.
    let listed = helpers::list(&pool).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id, listed[0].name.as_str()), (id, "Workshop"));
    assert!(!listed[0].paired);
    assert!(!listed[0].connected);

    // Another code pairs nothing.
    let wrong = helpers::redeem(&pool, &hash_secret("AAAA-BBBB-CCCC"), now(), &[1; 32])
        .await
        .unwrap();
    assert_eq!(wrong, None);

    let key = hash_secret("rch_first");
    assert_eq!(
        helpers::redeem(&pool, &code, now(), &key).await.unwrap(),
        Some(id)
    );
    // The second time it is used up, and the first key stays.
    let other = hash_secret("rch_second");
    assert_eq!(
        helpers::redeem(&pool, &code, now(), &other).await.unwrap(),
        None
    );
    let helper = helpers::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(helper.id, id);
    assert!(helper.paired);
    assert!(helpers::by_key(&pool, &other).await.unwrap().is_none());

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
    let id = helpers::create_pending(&pool, "Workshop", None, &code, at + Duration::minutes(10))
        .await
        .unwrap();
    let key = hash_secret("rch_key");
    for late in [Duration::minutes(10), Duration::minutes(11)] {
        assert_eq!(
            helpers::redeem(&pool, &code, at + late, &key)
                .await
                .unwrap(),
            None
        );
    }
    assert!(helpers::by_key(&pool, &key).await.unwrap().is_none());
    // Just inside its ten minutes it still works.
    let just = at + Duration::minutes(10) - Duration::seconds(1);
    assert_eq!(
        helpers::redeem(&pool, &code, just, &key).await.unwrap(),
        Some(id)
    );
}

#[tokio::test]
async fn a_helper_is_renamed_and_seen() {
    let pool = test_db().await;
    let key = hash_secret("rch_key");
    let id = paired(&pool, "Workshop", "rch_key").await;
    helpers::rename(&pool, id, " Garage ").await.unwrap();
    let at = now();
    helpers::seen(&pool, id, "linux-arm64", "0.1.0", 1, at)
        .await
        .unwrap();
    let h = helpers::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!(h.name, "Garage");
    assert_eq!(h.platform.as_deref(), Some("linux-arm64"));
    assert_eq!(h.version.as_deref(), Some("0.1.0"));
    assert_eq!(h.protocol, Some(1));
    assert_eq!(h.last_seen_at, Some(at));

    assert!(helpers::rename(&pool, id, "  ").await.is_err());
    assert!(
        helpers::rename(&pool, Uuid::new_v4(), "Shed")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn removing_a_helper_turns_its_printers_off() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let helper = paired(&pool, "Workshop", "rch_key").await;
    let other = paired(&pool, "Garage", "rch_other").await;
    let printer = bambu_printer(&app, "X1C").await;
    let elsewhere = bambu_printer(&app, "P1S").await;
    through(&pool, printer, helper).await;
    through(&pool, elsewhere, other).await;

    // The database itself refuses to drop a helper that printers still use.
    assert!(
        pool.run(q("DELETE FROM helpers WHERE id = $1").bind(helper))
            .await
            .is_err()
    );

    assert_eq!(helpers::remove(&pool, helper).await.unwrap(), vec![printer]);
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert!(!c.enabled);
    assert_eq!(c.helper_id, None);
    assert!(
        helpers::by_key(&pool, &hash_secret("rch_key"))
            .await
            .unwrap()
            .is_none()
    );
    // Another helper's printer is left as it was.
    let c = connections::get(&pool, elsewhere).await.unwrap().unwrap();
    assert!(c.enabled);
    assert_eq!(c.helper_id, Some(other));
    let left = helpers::list(&pool).await.unwrap();
    assert_eq!(left.iter().map(|h| h.id).collect::<Vec<_>>(), vec![other]);

    // It is gone: removing it again finds nothing.
    assert!(helpers::remove(&pool, helper).await.is_err());
}

#[tokio::test]
async fn changing_only_the_helper_keeps_the_pin() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let first = paired(&pool, "Workshop", "rch_key").await;
    let second = paired(&pool, "Garage", "rch_other").await;
    let printer = bambu_printer(&app, "X1C").await;
    assert!(
        connections::learn_pin(&pool, printer, HOST, PIN)
            .await
            .unwrap()
    );
    let me = connections::get(&pool, printer)
        .await
        .unwrap()
        .unwrap()
        .owner_id;

    for helper in [Some(first), Some(second), None] {
        connections::save(&pool, me, printer, bambu(HOST), HelperChange::Set(helper))
            .await
            .unwrap();
        let c = connections::get(&pool, printer).await.unwrap().unwrap();
        assert_eq!(c.helper_id, helper);
        assert_eq!(c.cert_pin.as_deref(), Some(PIN), "{helper:?}");
    }

    // Another address is another printer, through a helper as without one.
    let moved = SaveConnection {
        secret: Some("12345678".into()),
        ..bambu("192.168.1.51")
    };
    connections::save(&pool, me, printer, moved, HelperChange::Set(Some(first)))
        .await
        .unwrap();
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.helper_id, Some(first));
    assert_eq!(c.cert_pin, None);
}

/// Saving a connection through the API, which can't name a helper yet,
/// leaves the one it has.
#[tokio::test]
async fn saving_through_the_api_keeps_the_helper() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let helper = paired(&pool, "Workshop", "rch_key").await;
    let printer = bambu_printer(&app, "X1C").await;
    through(&pool, printer, helper).await;
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}/connection"),
        Some(json!({"kind": "bambu", "host": HOST, "serial": "01S00A", "enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.helper_id, Some(helper));
}

#[tokio::test]
async fn helpers_are_backed_up_without_codes() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let (uploads, backups) = (test_upload_dir(), test_upload_dir());
    st.uploads = Arc::new(uploads.clone());
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;

    let key = hash_secret("rch_key");
    let helper = paired(&pool, "Workshop", "rch_key").await;
    helpers::seen(&pool, helper, "linux-arm64", "0.1.0", 1, now())
        .await
        .unwrap();
    let waiting = pending(&pool, "Garage", "7KQ2-MX9P-4TRD").await;
    let printer = bambu_printer(&app, "X1C").await;
    pool.run(
        q("UPDATE printer_connections SET helper_id = $2 WHERE printer_id = $1")
            .bind(printer)
            .bind(helper),
    )
    .await
    .unwrap();

    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();

    // Since the backup: the helper was removed, and another was added.
    assert_eq!(helpers::remove(&pool, helper).await.unwrap(), vec![printer]);
    let later = paired(&pool, "Shed", "rch_later").await;

    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");

    // The paired helper is back with its name and its key, and the printer
    // goes through it again.
    let h = helpers::by_key(&pool, &key).await.unwrap().unwrap();
    assert_eq!((h.id, h.name.as_str()), (helper, "Workshop"));
    assert_eq!(h.platform.as_deref(), Some("linux-arm64"));
    assert_eq!(h.protocol, Some(1));
    assert!(h.paired);
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.helper_id, Some(helper));

    // The one that was waiting had only a code, which a backup doesn't
    // hold, so it could never be paired: it is gone, like the one added
    // since, and its code pairs nothing.
    let listed = helpers::list(&pool).await.unwrap();
    assert_eq!(
        listed.iter().map(|h| (h.id, h.paired)).collect::<Vec<_>>(),
        vec![(helper, true)]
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
    let again = helpers::redeem(
        &pool,
        &hash_secret("7KQ2-MX9P-4TRD"),
        now(),
        &hash_secret("rch_new"),
    )
    .await
    .unwrap();
    assert_eq!(again, None);
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

/// Kept, the helper is the one the row has when it is written.
#[tokio::test]
async fn keeping_the_helper_changes_nothing_about_it() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let helper = paired(&pool, "Workshop", "rch_key").await;
    let printer = bambu_printer(&app, "X1C").await;
    let me = connections::get(&pool, printer)
        .await
        .unwrap()
        .unwrap()
        .owner_id;
    // None before, none after.
    connections::save(&pool, me, printer, bambu(HOST), HelperChange::Keep)
        .await
        .unwrap();
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.helper_id, None);
    through(&pool, printer, helper).await;
    connections::save(&pool, me, printer, bambu(HOST), HelperChange::Keep)
        .await
        .unwrap();
    let c = connections::get(&pool, printer).await.unwrap().unwrap();
    assert_eq!(c.helper_id, Some(helper));
}

#[tokio::test]
async fn helpers_that_can_never_pair_are_swept() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let at = now();
    let kept = paired(&pool, "Workshop", "rch_key").await;
    let waiting = pending(&pool, "Garage", "AAAA-AAAA-AAAA").await;
    let run_out = helpers::create_pending(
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

    assert_eq!(helpers::sweep_unpaired(&pool, at).await.unwrap(), 2);
    let ids = |hs: Vec<rollcall::models::Helper>| hs.into_iter().map(|h| h.id).collect::<Vec<_>>();
    let mut left = ids(helpers::list(&pool).await.unwrap());
    left.sort();
    let mut want = vec![kept, waiting, used];
    want.sort();
    assert_eq!(left, want);
    assert!(!left.contains(&run_out) && !left.contains(&bare));

    // The one still waiting goes when its ten minutes are over.
    let later = at + Duration::minutes(11);
    assert_eq!(helpers::sweep_unpaired(&pool, later).await.unwrap(), 1);
    assert_eq!(helpers::sweep_unpaired(&pool, later).await.unwrap(), 0);
    let left = ids(helpers::list(&pool).await.unwrap());
    assert!(left.contains(&kept) && !left.contains(&waiting));
}

/// A connection that goes through a helper is never dialed directly.
#[tokio::test]
async fn a_helper_connection_is_not_dialed_directly() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let printers = st.printers.clone();
    let app = signed_in(st).await;
    let helper = paired(&pool, "Workshop", "rch_key").await;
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
        Some(json!({"kind": "moonraker", "host": format!("127.0.0.1:{port}"), "enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    through(&pool, printer, helper).await;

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
            Some(rollcall::connect::HELPER_AWAY)
        );
    }

    // Without the helper the same connection is dialed: the check above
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
