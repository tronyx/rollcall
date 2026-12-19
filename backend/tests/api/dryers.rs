//! Filament dryers, each with its slots.

use super::*;
use rollcall::db::{now, q};
use uuid::Uuid;

/// Before dryers had their own list, a drying session's dryer was an
/// equipment item. The migration moves each one used that way into
/// `dryers`, with a slot for each spool drying in it, and leaves the rest.
#[tokio::test]
async fn migration_moves_used_equipment_dryers() {
    let pool = empty_db().await;
    // Every migration before the one that adds dryers. On PostgreSQL this
    // needs `uuidv7()`, which version 18 has.
    let before = match &pool {
        Db::Pg(p) => sqlx::migrate!("./migrations/postgres").run_to(86, p).await,
        Db::Sqlite(p) => sqlx::migrate!("./migrations/sqlite").run_to(75, p).await,
        Db::MySql(p) => sqlx::migrate!("./migrations/mysql").run_to(77, p).await,
    };
    before.unwrap();

    let me = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at) \
             VALUES ($1, 'alice', 'x', true, $2, $2)",
        )
        .bind(me)
        .bind(now()),
    )
    .await
    .unwrap();
    let brand = Uuid::new_v4();
    pool.run(
        q("INSERT INTO brands (id, name, created_at, updated_at) VALUES ($1, 'Acme', $2, $2)")
            .bind(brand)
            .bind(now()),
    )
    .await
    .unwrap();
    let filament = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO filaments (id, owner_id, brand_id, material_id, color_name) \
             SELECT $1, $2, $3, id, 'Black' FROM materials WHERE code = 'PLA'",
        )
        .bind(filament)
        .bind(me)
        .bind(brand),
    )
    .await
    .unwrap();
    let mut equipment = Vec::new();
    for name in ["Sunlu S4", "Spare nozzle"] {
        let id = Uuid::new_v4();
        pool.run(
            q(
                "INSERT INTO equipment (id, owner_id, category, name, created_at, updated_at) \
                 VALUES ($1, $2, 'equipment', $3, $4, $4)",
            )
            .bind(id)
            .bind(me)
            .bind(name)
            .bind(now()),
        )
        .await
        .unwrap();
        equipment.push(id);
    }
    let (dryer, nozzle) = (equipment[0], equipment[1]);

    // Two spools drying in it now, and one that dried there before.
    let start = now() - chrono::Duration::hours(3);
    let mut sessions = Vec::new();
    let mut spools = Vec::new();
    for (i, ended) in [false, false, true].into_iter().enumerate() {
        let spool = Uuid::new_v4();
        spools.push(spool);
        pool.run(
            q("INSERT INTO spools \
               (id, owner_id, filament_id, status, initial_weight_g, remaining_weight_g) \
               VALUES ($1, $2, $3, $4, 1000, 1000)")
            .bind(spool)
            .bind(me)
            .bind(filament)
            .bind(if ended { "active" } else { "drying" }),
        )
        .await
        .unwrap();
        let id = Uuid::new_v4();
        // The finished one started first; the second running one started
        // before the first, so it gets slot 1.
        let started = start + chrono::Duration::minutes([20, 10, 0][i]);
        pool.run(
            q("INSERT INTO drying_sessions \
               (id, spool_id, batch_id, dryer_id, started_at, ended_at, ended_by, created_at) \
               VALUES ($1, $2, $3, $4, $5, $6, $7, $5)")
            .bind(id)
            .bind(spool)
            .bind(Uuid::new_v4())
            .bind(dryer)
            .bind(started)
            .bind(ended.then(|| started + chrono::Duration::hours(1)))
            .bind(ended.then_some("hand")),
        )
        .await
        .unwrap();
        sessions.push(id);
    }
    // The first spool also has an older session running, in no dryer: it
    // is over after the migration.
    let twice = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO drying_sessions (id, spool_id, batch_id, started_at, created_at) \
           VALUES ($1, $2, $3, $4, $4)",
        )
        .bind(twice)
        .bind(spools[0])
        .bind(Uuid::new_v4())
        .bind(start - chrono::Duration::hours(1)),
    )
    .await
    .unwrap();
    // Two dryers with the same longest name: the later one's is cut to fit
    // its " (2)".
    let long = "x".repeat(200);
    let mut clash = Vec::new();
    for minutes in [0, 1] {
        let (id, session) = (Uuid::new_v4(), Uuid::new_v4());
        let made = start + chrono::Duration::minutes(minutes);
        pool.run(
            q(
                "INSERT INTO equipment (id, owner_id, category, name, created_at, updated_at) \
                 VALUES ($1, $2, 'equipment', $3, $4, $4)",
            )
            .bind(id)
            .bind(me)
            .bind(&long)
            .bind(made),
        )
        .await
        .unwrap();
        pool.run(
            q("INSERT INTO drying_sessions \
               (id, spool_id, batch_id, dryer_id, started_at, ended_at, ended_by, created_at) \
               VALUES ($1, $2, $3, $4, $5, $5, 'hand', $5)")
            .bind(session)
            .bind(spools[2])
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(made),
        )
        .await
        .unwrap();
        clash.push(id);
    }

    rollcall::db::migrate(&pool).await.unwrap();

    let dryers: Vec<(Uuid, Uuid, String, i32)> = pool
        .all(q("SELECT id, owner_id, name, slots FROM dryers"))
        .await
        .unwrap();
    let named = |id: Uuid| dryers.iter().find(|d| d.0 == id).unwrap().clone();
    assert_eq!(dryers.len(), 3);
    assert_eq!(named(dryer), (dryer, me, "Sunlu S4".to_string(), 2));
    assert_eq!(named(clash[0]).2, long);
    assert_eq!(named(clash[1]).2, format!("{} (2)", "x".repeat(190)));
    let (ended_at, ended_by): (Option<chrono::DateTime<chrono::Utc>>, Option<String>) = pool
        .one(q("SELECT ended_at, ended_by FROM drying_sessions WHERE id = $1").bind(twice))
        .await
        .unwrap();
    assert!(ended_at.is_some());
    assert_eq!(ended_by.as_deref(), Some("other"));
    for (id, slot) in sessions.iter().zip([Some(2), Some(1), None]) {
        let (got_dryer, got_slot, name): (Option<Uuid>, Option<i32>, Option<String>) = pool
            .one(
                q("SELECT dryer_id, slot, dryer_name FROM drying_sessions WHERE id = $1").bind(*id),
            )
            .await
            .unwrap();
        assert_eq!(got_dryer, Some(dryer));
        assert_eq!(got_slot, slot, "session {id}");
        assert_eq!(name.as_deref(), Some("Sunlu S4"));
    }
    let left: Vec<Uuid> = pool.column(q("SELECT id FROM equipment")).await.unwrap();
    assert_eq!(
        left,
        [nozzle],
        "the dryer left equipment, the nozzle stayed"
    );
}

#[tokio::test]
async fn dryers_are_added_listed_changed_and_deleted() {
    let app = app(test_db().await).await;
    let (status, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "  Sunlu S4 ", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    assert_eq!(dryer["name"], "Sunlu S4");
    assert_eq!(dryer["slots"], 2);
    assert_eq!(dryer["drying"], json!([]));
    let id = dryer["id"].as_str().unwrap().to_string();

    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], id.as_str());

    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/dryers/{id}"),
        Some(json!({ "name": "Sunlu S4", "model": "S4", "slots": 4, "notes": "Garage" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["slots"], 4);
    assert_eq!(changed["model"], "S4");
    assert_eq!(changed["notes"], "Garage");

    let (status, _) = call(&app, Method::DELETE, &format!("/dryers/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn dryer_rules() {
    let st = state(test_db().await);
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (other, _) = as_user_in(st, "bob").await;
    for (name, slots) in [("Zero", 0), ("Many", 33)] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/dryers",
            Some(json!({ "name": name, "slots": slots })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["message"], "A dryer has 1 to 32 slots.");
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "  ", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    let id = dryer["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "sunlu s4", "slots": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Another account's dryer isn't there, and its name is free.
    let (_, list) = call(&other, Method::GET, "/dryers", None).await;
    assert_eq!(list, json!([]));
    let (status, _) = call(
        &other,
        Method::PUT,
        &format!("/dryers/{id}"),
        Some(json!({ "name": "Mine now", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&other, Method::DELETE, &format!("/dryers/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &other,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

/// A running session takes a slot: the dryer lists it, can't lose that
/// slot, and can't be deleted.
#[tokio::test]
async fn a_dryer_with_spools_in_it_is_kept() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st, "alice").await;
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 4 })),
    )
    .await;
    let id: Uuid = dryer["id"].as_str().unwrap().parse().unwrap();
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let spool: Uuid = spool["id"].as_str().unwrap().parse().unwrap();
    pool.run(q("UPDATE spools SET status = 'drying' WHERE id = $1").bind(spool))
        .await
        .unwrap();
    let session = Uuid::new_v4();
    pool.run(
        q("INSERT INTO drying_sessions \
           (id, spool_id, batch_id, dryer_id, dryer_name, slot, started_at, created_at) \
           VALUES ($1, $2, $3, $4, 'Sunlu S4', 3, $5, $5)")
        .bind(session)
        .bind(spool)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(now()),
    )
    .await
    .unwrap();

    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    assert_eq!(list[0]["drying"][0]["id"], session.to_string().as_str());
    assert_eq!(list[0]["drying"][0]["slot"], 3);

    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/dryers/{id}"),
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "Slot 3 is in use. Take that spool out first."
    );
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/dryers/{id}"),
        Some(json!({ "name": "Sunlu S4", "slots": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = call(&app, Method::DELETE, &format!("/dryers/{id}"), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "Spools are drying in it. Take them out first."
    );
}

#[tokio::test]
async fn history_keeps_a_deleted_dryers_name() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st, "alice").await;
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    let id = dryer["id"].as_str().unwrap().to_string();
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let spool = spool["id"].as_str().unwrap().to_string();
    pool.run(
        q("UPDATE spools SET status = 'active' WHERE id = $1").bind(spool.parse::<Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (status, sessions) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [spool], "dryer_id": id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sessions}");
    let session = sessions[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/drying/{session}/end"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = call(&app, Method::DELETE, &format!("/dryers/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, history) = call(&app, Method::GET, &format!("/spools/{spool}/drying"), None).await;
    assert_eq!(history["sessions"][0]["dryer_name"], "Sunlu S4");
    assert_eq!(history["sessions"][0]["dryer_id"], Value::Null);
}

/// A dryer with `slots` slots, and its id.
async fn add_dryer(app: &Router, slots: i32) -> String {
    let (status, dryer) = call(
        app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": slots })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    dryer["id"].as_str().unwrap().to_string()
}

/// A new spool's id.
async fn add_spool(app: &Router, color: &str) -> String {
    let (status, spool) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool(color, "#00ff00", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    spool["id"].as_str().unwrap().to_string()
}

async fn dry(app: &Router, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, "/spools/drying", Some(body)).await
}

#[tokio::test]
async fn drying_fills_free_slots() {
    let app = app(test_db().await).await;
    let dryer = add_dryer(&app, 3).await;
    let first = add_spool(&app, "Green").await;
    let (status, body) = dry(
        &app,
        json!({ "spool_ids": [first], "dryer_id": dryer, "slots": [{ "spool_id": first, "slot": 1 }] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body[0]["slot"], 1);

    let (a, b) = (add_spool(&app, "Red").await, add_spool(&app, "Blue").await);
    let (status, body) = dry(&app, json!({ "spool_ids": [a, b], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body[0]["spool_id"], a.as_str());
    assert_eq!(body[0]["slot"], 2);
    assert_eq!(body[1]["slot"], 3);

    // Without a dryer, no slot.
    let c = add_spool(&app, "White").await;
    let (_, body) = dry(&app, json!({ "spool_ids": [c] })).await;
    assert_eq!(body[0]["slot"], Value::Null);
}

#[tokio::test]
async fn drying_refuses_taken_and_bad_slots() {
    let app = app(test_db().await).await;
    let dryer = add_dryer(&app, 4).await;
    let (a, b) = (add_spool(&app, "Red").await, add_spool(&app, "Blue").await);
    let slot = |id: &str, n: i32| json!({ "spool_id": id, "slot": n });
    for (body, code, message) in [
        (
            json!({ "spool_ids": [a], "slots": [slot(&a, 1)] }),
            StatusCode::BAD_REQUEST,
            "Pick the dryer for the slots.",
        ),
        (
            json!({ "spool_ids": [a], "dryer_id": dryer, "slots": [slot(&a, 5)] }),
            StatusCode::BAD_REQUEST,
            "Sunlu S4 has slots 1 to 4.",
        ),
        (
            json!({ "spool_ids": [a], "dryer_id": dryer, "slots": [slot(&a, 0)] }),
            StatusCode::BAD_REQUEST,
            "Sunlu S4 has slots 1 to 4.",
        ),
        (
            json!({ "spool_ids": [a, b], "dryer_id": dryer, "slots": [slot(&a, 2), slot(&b, 2)] }),
            StatusCode::BAD_REQUEST,
            "Slot 2 is picked for two spools.",
        ),
    ] {
        let (status, got) = dry(&app, body).await;
        assert_eq!(status, code, "{got}");
        assert_eq!(got["error"]["message"], message);
    }

    // Slot 2 taken, then slots 1, 3 and 4: one spool fits, not two.
    let (status, got) = dry(
        &app,
        json!({ "spool_ids": [a], "dryer_id": dryer, "slots": [slot(&a, 2)] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (status, got) = dry(
        &app,
        json!({ "spool_ids": [b], "dryer_id": dryer, "slots": [slot(&b, 2)] }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{got}");
    assert_eq!(got["error"]["message"], "Slot 2 of Sunlu S4 is in use.");
    let mut more = Vec::new();
    for color in ["White", "Black"] {
        more.push(add_spool(&app, color).await);
    }
    let (status, got) = dry(&app, json!({ "spool_ids": more, "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (status, got) = dry(
        &app,
        json!({ "spool_ids": [b, add_spool(&app, "Grey").await], "dryer_id": dryer }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{got}");
    assert_eq!(
        got["error"]["message"],
        "Sunlu S4 has 1 free slot for 2 spools."
    );
    // Refused, nothing changed.
    let (_, s) = call(&app, Method::GET, &format!("/spools/{b}"), None).await;
    assert_ne!(s["status"], "drying", "{s}");
}

/// A spool shared with me to edit, dried in my dryer, is in my dryer's
/// list and takes its slot.
#[tokio::test]
async fn shared_spool_counts_in_my_dryer() {
    let st = state(test_db().await);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st, "bob").await;
    let (_, shelf) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shelf", "kind": "shelf" })),
    )
    .await;
    let shelf = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Black", "000", 800.0);
    body["location_id"] = json!(shelf);
    let (_, spool) = call(&alice, Method::POST, "/spools", Some(body)).await;
    let spool = spool["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{shelf}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let dryer = add_dryer(&bob, 1).await;
    let (status, got) = dry(&bob, json!({ "spool_ids": [spool], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (_, list) = call(&bob, Method::GET, "/dryers", None).await;
    assert_eq!(list[0]["drying"][0]["spool_id"], spool.as_str(), "{list}");
    assert_eq!(list[0]["drying"][0]["slot"], 1);

    let mine = add_spool(&bob, "Red").await;
    let (status, got) = dry(&bob, json!({ "spool_ids": [mine], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{got}");
    assert_eq!(
        got["error"]["message"],
        "Sunlu S4 has 0 free slots for 1 spool."
    );
}

/// A spool set to another status while drying ends its session as
/// `other`. Changing the status sets "last dried", as any change out of
/// Drying does; closing the session doesn't set it again.
#[tokio::test]
async fn status_change_closes_as_other() {
    let app = app(test_db().await).await;
    let dryer = add_dryer(&app, 2).await;
    let spool = add_spool(&app, "Green").await;
    let (status, got) = dry(&app, json!({ "spool_ids": [spool], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (_, mut update) = call(&app, Method::GET, &format!("/spools/{spool}"), None).await;
    update["status"] = json!("active");
    let (status, changed) =
        call(&app, Method::PUT, &format!("/spools/{spool}"), Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert!(changed["last_dried_at"].is_string(), "{changed}");

    // Listing the dryers closes the session; the slot is free again.
    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    assert_eq!(list[0]["drying"], json!([]));
    let (_, d) = call(&app, Method::GET, &format!("/spools/{spool}/drying"), None).await;
    assert_eq!(d["sessions"][0]["ended_by"], "other", "{d}");
    assert!(d["sessions"][0]["ended_at"].is_string(), "{d}");
    let (_, s) = call(&app, Method::GET, &format!("/spools/{spool}"), None).await;
    assert_eq!(s["last_dried_at"], changed["last_dried_at"], "{s}");
}

/// A run with a spool that is drying already is refused as a whole: the
/// spool before it, changed in the same transaction, is left as it was.
#[tokio::test]
async fn drying_twice_changes_nothing() {
    let app = app(test_db().await).await;
    let (a, b) = (add_spool(&app, "Red").await, add_spool(&app, "Blue").await);
    let (_, mut update) = call(&app, Method::GET, &format!("/spools/{a}"), None).await;
    update["status"] = json!("active");
    let (status, got) = call(&app, Method::PUT, &format!("/spools/{a}"), Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let (status, got) = dry(&app, json!({ "spool_ids": [b] })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");

    let (status, got) = dry(&app, json!({ "spool_ids": [a, b] })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{got}");
    let message = got["error"]["message"].as_str().unwrap();
    assert!(
        message.ends_with("is drying already. End that session first."),
        "{message}"
    );
    let (_, s) = call(&app, Method::GET, &format!("/spools/{a}"), None).await;
    assert_eq!(s["status"], "active", "{s}");
    let (_, d) = call(&app, Method::GET, &format!("/spools/{a}/drying"), None).await;
    assert_eq!(d["sessions"], json!([]), "{d}");
}

#[tokio::test]
async fn timer_end_frees_the_slot() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let dryer = add_dryer(&app, 1).await;
    let spool = add_spool(&app, "Green").await;
    let (status, got) = dry(
        &app,
        json!({ "spool_ids": [spool], "dryer_id": dryer, "planned_min": 60 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let session: Uuid = got[0]["id"].as_str().unwrap().parse().unwrap();
    pool.run(
        q("UPDATE drying_sessions SET started_at = $1 WHERE id = $2")
            .bind(now() - chrono::Duration::hours(2))
            .bind(session),
    )
    .await
    .unwrap();
    let done = rollcall::repo::drying::finish_due(&pool).await.unwrap();
    assert_eq!(done.len(), 1);

    let other = add_spool(&app, "Red").await;
    let (status, got) = dry(&app, json!({ "spool_ids": [other], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    assert_eq!(got[0]["slot"], 1);
}

/// A spool's drying runs, newest first.
async fn runs(app: &Router, spool: &str) -> Vec<Value> {
    let (status, d) = call(app, Method::GET, &format!("/spools/{spool}/drying"), None).await;
    assert_eq!(status, StatusCode::OK, "{d}");
    d["sessions"].as_array().unwrap().clone()
}

/// A run started by a way into Drying other than the Dry dialog: in no
/// dryer or slot, running, with what the filament (or its material) says
/// about drying, as the Dry dialog starts from. The test spools are PETG,
/// whose material dries for 8 h at 65°C.
fn assert_filament_run(run: &Value) {
    assert!(run["ended_at"].is_null(), "{run}");
    assert!(run["started_at"].is_string(), "{run}");
    for key in ["dryer_id", "slot", "ended_by"] {
        assert!(run[key].is_null(), "{key}: {run}");
    }
    assert_eq!(run["planned_min"], 480, "{run}");
    assert_eq!(run["temperature_c"], 65, "{run}");
}

/// A spool added as Drying through the API starts a run with it.
#[tokio::test]
async fn a_spool_added_drying_gets_a_run() {
    let app = app(test_db().await).await;
    let mut body = new_spool("Green", "#00ff00", 800.0);
    body["status"] = json!("drying");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let id = spool["id"].as_str().unwrap();
    let got = runs(&app, id).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_filament_run(&got[0]);
    let (_, running) = call(&app, Method::GET, "/spools/drying", None).await;
    assert_eq!(running[0]["spool_id"], id, "{running}");
}

/// Setting a spool to Drying with an edit starts a run; editing it while
/// it dries starts no second one, and the Dry dialog then says it's drying
/// already. Changing the status ends the run as `other`.
#[tokio::test]
async fn a_status_change_to_drying_starts_one_run() {
    let app = app(test_db().await).await;
    let spool = add_spool(&app, "Green").await;
    let uri = format!("/spools/{spool}");
    let (_, mut update) = call(&app, Method::GET, &uri, None).await;
    update["status"] = json!("drying");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update.clone())).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let got = runs(&app, &spool).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_filament_run(&got[0]);

    update["notes"] = json!("In the box");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update.clone())).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(runs(&app, &spool).await.len(), 1);
    let (status, got) = dry(&app, json!({ "spool_ids": [spool] })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{got}");
    assert_eq!(runs(&app, &spool).await.len(), 1);

    update["status"] = json!("active");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let got = runs(&app, &spool).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["ended_by"], "other", "{got:?}");
    assert!(got[0]["ended_at"].is_string(), "{got:?}");
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_drying"], 0, "{stats}");
}

/// Setting several spools to Drying at once starts a run for each.
#[tokio::test]
async fn a_batch_set_to_drying_starts_runs() {
    let app = app(test_db().await).await;
    let (a, b) = (add_spool(&app, "Red").await, add_spool(&app, "Blue").await);
    let (status, got) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [a, b], "action": "status", "status": "drying" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["changed"], 2, "{got}");
    for spool in [&a, &b] {
        let got = runs(&app, spool).await;
        assert_eq!(got.len(), 1, "{got:?}");
        assert_filament_run(&got[0]);
    }
}

/// Taking the spool in use out of a drying entry of several takes its run
/// along; what's left of the entry is sealed and has none running.
#[tokio::test]
async fn taking_a_drying_spool_out_takes_its_run() {
    let app = app(test_db().await).await;
    let mut body = new_spool("Green", "#00ff00", 1800.0);
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    body["status"] = json!("active");
    let (status, entry) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{entry}");
    let entry = entry["id"].as_str().unwrap().to_string();
    let (status, got) = dry(&app, json!({ "spool_ids": [entry] })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let run = got[0]["id"].clone();

    let (status, new) = call(&app, Method::POST, &format!("/spools/{entry}/split"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{new}");
    assert_eq!(new["status"], "drying", "{new}");
    let new = new["id"].as_str().unwrap();
    let got = runs(&app, new).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["id"], run);
    assert!(got[0]["ended_at"].is_null(), "{got:?}");
    let (_, left) = call(&app, Method::GET, &format!("/spools/{entry}"), None).await;
    assert_eq!(left["status"], "sealed", "{left}");
    assert_eq!(runs(&app, &entry).await, Vec::<Value>::new());
}

/// Merging two drying entries keeps one run going: the one merged in ends
/// as `other`, and its history stays.
#[tokio::test]
async fn merging_drying_entries_keeps_one_run() {
    let app = app(test_db().await).await;
    let (a, b) = (
        add_spool(&app, "Green").await,
        add_spool(&app, "Green").await,
    );
    let (status, got) = dry(&app, json!({ "spool_ids": [a, b] })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (status, merged) = call(
        &app,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["status"], "drying", "{merged}");
    let got = runs(&app, &a).await;
    assert_eq!(got.len(), 2, "{got:?}");
    let open = got.iter().filter(|r| r["ended_at"].is_null()).count();
    assert_eq!(open, 1, "{got:?}");
    assert!(got.iter().any(|r| r["ended_by"] == "other"), "{got:?}");
}

/// A spool that is drying without a run (set so through the API before
/// this version) gets one on upgrade, from when the activity feed says it
/// went to dry, else from its last change. One with a run keeps it.
#[tokio::test]
async fn migration_starts_runs_for_drying_spools() {
    let pool = empty_db().await;
    // Every migration before the one that starts the runs.
    let before = match &pool {
        Db::Pg(p) => sqlx::migrate!("./migrations/postgres").run_to(87, p).await,
        Db::Sqlite(p) => sqlx::migrate!("./migrations/sqlite").run_to(76, p).await,
        Db::MySql(p) => sqlx::migrate!("./migrations/mysql").run_to(78, p).await,
    };
    before.unwrap();

    let me = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at) \
             VALUES ($1, 'alice', 'x', true, $2, $2)",
        )
        .bind(me)
        .bind(now()),
    )
    .await
    .unwrap();
    let brand = Uuid::new_v4();
    pool.run(
        q("INSERT INTO brands (id, name, created_at, updated_at) VALUES ($1, 'Acme', $2, $2)")
            .bind(brand)
            .bind(now()),
    )
    .await
    .unwrap();
    let filament = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO filaments (id, owner_id, brand_id, material_id, color_name) \
             SELECT $1, $2, $3, id, 'Black' FROM materials WHERE code = 'PLA'",
        )
        .bind(filament)
        .bind(me)
        .bind(brand),
    )
    .await
    .unwrap();
    // Seconds are enough: the databases keep at least microseconds.
    let base = now();
    let base = base - chrono::Duration::nanoseconds(base.timestamp_subsec_nanos().into());
    let at = |hours: i64| base - chrono::Duration::hours(hours);
    // A filament with its own drying time and temperature, and one whose
    // material has none.
    let own = Uuid::new_v4();
    pool.run(
        q("INSERT INTO filaments \
             (id, owner_id, brand_id, material_id, color_name, drying_temp_c, drying_time_min) \
             SELECT $1, $2, $3, id, 'White', 55, 360 FROM materials WHERE code = 'PLA'")
        .bind(own)
        .bind(me)
        .bind(brand),
    )
    .await
    .unwrap();
    pool.run(q(
        "UPDATE materials SET default_drying_temp_c = NULL, default_drying_time_min = NULL \
         WHERE code = 'PETG'",
    ))
    .await
    .unwrap();
    let bare = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO filaments (id, owner_id, brand_id, material_id, color_name) \
             SELECT $1, $2, $3, id, 'Blue' FROM materials WHERE code = 'PETG'",
        )
        .bind(bare)
        .bind(me)
        .bind(brand),
    )
    .await
    .unwrap();
    // 0: from the feed; 1: from its last change, own filament; 2: sealed;
    // 3: with a run; 4: from the feed, its time up already; 5: from the
    // mark the notifications kept; 6: no drying time anywhere.
    let mut spools = Vec::new();
    for (status, fil) in [
        ("drying", filament),
        ("drying", own),
        ("sealed", filament),
        ("drying", filament),
        ("drying", filament),
        ("drying", filament),
        ("drying", bare),
    ] {
        let id = Uuid::new_v4();
        pool.run(
            q("INSERT INTO spools \
               (id, owner_id, filament_id, status, initial_weight_g, remaining_weight_g, \
                created_at, updated_at) \
               VALUES ($1, $2, $3, $4, 1000, 1000, $5, $6)")
            .bind(id)
            .bind(me)
            .bind(fil)
            .bind(status)
            .bind(at(12))
            .bind(at(2)),
        )
        .await
        .unwrap();
        spools.push(id);
    }
    for (spool, detail, hours) in [
        (0, "sealed → drying", 6),
        (0, "Shelf → Box", 4),
        (0, "drying → active", 8),
        (4, "Shelf → Box, active → drying", 10),
        // An earlier time it dried: the mark, later, wins.
        (5, "sealed → drying", 20),
    ] {
        pool.run(
            q("INSERT INTO activity \
               (id, owner_id, actor_id, spool_id, action, subject, detail, created_at) \
               VALUES ($1, $2, $2, $3, 'changed', 'Acme PLA · Black', $4, $5)")
            .bind(Uuid::new_v4())
            .bind(me)
            .bind(spools[spool])
            .bind(detail)
            .bind(at(hours)),
        )
        .await
        .unwrap();
    }
    pool.run(
        q("INSERT INTO notification_state (owner_id, event_key, created_at) VALUES ($1, $2, $3)")
            .bind(me)
            .bind(format!("drying:{}", spools[5]))
            .bind(at(3)),
    )
    .await
    .unwrap();
    let kept = Uuid::new_v4();
    pool.run(
        q(
            "INSERT INTO drying_sessions (id, spool_id, batch_id, planned_min, started_at, created_at) \
             VALUES ($1, $2, $3, 240, $4, $4)",
        )
        .bind(kept)
        .bind(spools[3])
        .bind(Uuid::new_v4())
        .bind(at(1)),
    )
    .await
    .unwrap();

    rollcall::db::migrate(&pool).await.unwrap();

    type Run = (
        Uuid,
        Option<Uuid>,
        Option<i32>,
        Option<i16>,
        Option<i32>,
        chrono::DateTime<chrono::Utc>,
        Option<chrono::DateTime<chrono::Utc>>,
    );
    let runs = |spool: Uuid| {
        let pool = pool.clone();
        async move {
            let got: Vec<Run> = pool
                .all(
                    q(
                        "SELECT id, dryer_id, slot, temperature_c, planned_min, started_at, \
                       ended_at FROM drying_sessions WHERE spool_id = $1",
                    )
                    .bind(spool),
                )
                .await
                .unwrap();
            got
        }
    };
    for (spool, started, temp, planned) in [
        (spools[0], at(6), Some(50), Some(480)),
        (spools[1], at(2), Some(55), Some(360)),
        (spools[5], at(3), Some(50), Some(480)),
        (spools[6], at(2), None, None),
    ] {
        let got = runs(spool).await;
        assert_eq!(got.len(), 1, "{got:?}");
        let (_, dryer, slot, got_temp, got_planned, began, ended) = got[0];
        assert_eq!(
            (dryer, slot, got_temp, got_planned, ended),
            (None, None, temp, planned, None),
            "spool {spool}"
        );
        assert_eq!(began, started, "spool {spool}");
    }
    // Its time was up before the upgrade: the run is over, by the timer,
    // when it was up, the spool is back to Active and dried then, and the
    // notice for it counts as sent, so upgrading tells nothing.
    let got = runs(spools[4]).await;
    assert_eq!(got.len(), 1, "{got:?}");
    let (done, _, _, _, planned, began, ended) = got[0];
    assert_eq!((began, planned, ended), (at(10), Some(480), Some(at(2))));
    let (by,): (Option<String>,) = pool
        .one(q("SELECT ended_by FROM drying_sessions WHERE id = $1").bind(done))
        .await
        .unwrap();
    assert_eq!(by.as_deref(), Some("timer"));
    let (status, dried): (String, Option<chrono::DateTime<chrono::Utc>>) = pool
        .one(q("SELECT status, last_dried_at FROM spools WHERE id = $1").bind(spools[4]))
        .await
        .unwrap();
    assert_eq!((status.as_str(), dried), ("active", Some(at(2))));
    let keys: Vec<String> = pool
        .column(
            q("SELECT event_key FROM notification_state WHERE owner_id = $1 ORDER BY event_key")
                .bind(me),
        )
        .await
        .unwrap();
    assert_eq!(keys, [format!("dried:{done}")], "the mark is gone");
    assert!(runs(spools[2]).await.is_empty());
    let got = runs(spools[3]).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, kept);
}

/// A spool set to Drying through the API dries as long and as hot as its
/// own filament says, before its material.
#[tokio::test]
async fn a_run_takes_the_filaments_own_drying() {
    let app = app(test_db().await).await;
    let mut body = new_spool("Green", "#00ff00", 800.0);
    body["filament"]["drying_temp_c"] = json!(55);
    body["filament"]["drying_time_min"] = json!(240);
    body["status"] = json!("drying");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let got = runs(&app, spool["id"].as_str().unwrap()).await;
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["planned_min"], 240, "{got:?}");
    assert_eq!(got[0]["temperature_c"], 55, "{got:?}");
    assert!(got[0]["ends_at"].is_string(), "{got:?}");
}

/// With no drying time on the filament or its material, the run has no
/// planned time and goes on until someone ends it.
#[tokio::test]
async fn a_run_without_a_drying_time_runs_until_ended() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    pool.run(q(
        "UPDATE materials SET default_drying_temp_c = NULL, default_drying_time_min = NULL \
         WHERE code = 'PETG'",
    ))
    .await
    .unwrap();
    let spool = add_spool(&app, "Green").await;
    let uri = format!("/spools/{spool}");
    let (_, mut update) = call(&app, Method::GET, &uri, None).await;
    update["status"] = json!("drying");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let got = runs(&app, &spool).await;
    assert_eq!(got.len(), 1, "{got:?}");
    for key in ["planned_min", "temperature_c", "ends_at", "ended_at"] {
        assert!(got[0][key].is_null(), "{key}: {got:?}");
    }
    let done = rollcall::repo::drying::finish_due(&pool).await.unwrap();
    assert!(done.is_empty());
}

/// The timer ends a run started by a status change when the filament's
/// time is up, like any timed run: the spool is Active again and dried then.
#[tokio::test]
async fn the_timer_ends_a_run_from_a_status_change() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let spool = add_spool(&app, "Green").await;
    let uri = format!("/spools/{spool}");
    let (_, mut update) = call(&app, Method::GET, &uri, None).await;
    update["status"] = json!("drying");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update)).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let run: Uuid = runs(&app, &spool).await[0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    pool.run(
        q("UPDATE drying_sessions SET started_at = $1 WHERE id = $2")
            .bind(now() - chrono::Duration::hours(9))
            .bind(run),
    )
    .await
    .unwrap();
    let done = rollcall::repo::drying::finish_due(&pool).await.unwrap();
    assert_eq!(done.len(), 1);
    let got = runs(&app, &spool).await;
    assert_eq!(got[0]["ended_by"], "timer", "{got:?}");
    let (_, s) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(s["status"], "active", "{s}");
    assert_eq!(s["last_dried_at"], got[0]["ended_at"], "{s}");
}

/// The open runs of a spool, read straight from the table: reading them
/// through the API would close a stale one first.
async fn open_runs(pool: &Db, spool: &str) -> Vec<Uuid> {
    let spool: Uuid = spool.parse().unwrap();
    pool.column(
        q("SELECT id FROM drying_sessions WHERE spool_id = $1 AND ended_at IS NULL").bind(spool),
    )
    .await
    .unwrap()
}

/// Leaving Drying ends the run in the same step, so going back to Drying
/// at once starts a fresh run, not the old one with its old start.
#[tokio::test]
async fn drying_again_at_once_starts_a_fresh_run() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let spool = add_spool(&app, "Green").await;
    let uri = format!("/spools/{spool}");
    let (_, mut update) = call(&app, Method::GET, &uri, None).await;
    update["status"] = json!("drying");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update.clone())).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let first = open_runs(&pool, &spool).await;
    assert_eq!(first.len(), 1);

    update["status"] = json!("active");
    let (status, got) = call(&app, Method::PUT, &uri, Some(update.clone())).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert!(open_runs(&pool, &spool).await.is_empty());

    let (status, got) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [spool], "action": "status", "status": "drying" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let second = open_runs(&pool, &spool).await;
    assert_eq!(second.len(), 1);
    assert_ne!(second, first);
    let got = runs(&app, &spool).await;
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[1]["ended_by"], "other", "{got:?}");
}

/// A drying spool used up by its weight ends its run then.
#[tokio::test]
async fn using_up_a_drying_spool_ends_its_run() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let spool = add_spool(&app, "Green").await;
    let (status, got) = dry(&app, json!({ "spool_ids": [spool] })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let (status, got) = call(
        &app,
        Method::POST,
        &format!("/spools/{spool}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 250 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["spool"]["status"], "empty", "{got}");
    assert!(open_runs(&pool, &spool).await.is_empty());
}

/// Merging into an entry that left Drying with its run still open keeps
/// the run of the drying entry merged in, not the stale one.
#[tokio::test]
async fn merging_keeps_the_live_run_not_a_stale_one() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (a, b) = (
        add_spool(&app, "Green").await,
        add_spool(&app, "Green").await,
    );
    let (status, got) = dry(&app, json!({ "spool_ids": [a, b] })).await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    let live = open_runs(&pool, &b).await;
    // `a` leaves Drying the way an older version did: its run stays open.
    let a_id: Uuid = a.parse().unwrap();
    pool.run(q("UPDATE spools SET status = 'sealed' WHERE id = $1").bind(a_id))
        .await
        .unwrap();
    let (status, merged) = call(
        &app,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    assert_eq!(merged["status"], "drying", "{merged}");
    assert_eq!(open_runs(&pool, &a).await, live);
}

/// A dryer's list of what is drying carries each spool's colours, so its
/// card can draw them without reading every spool.
#[tokio::test]
async fn drying_runs_carry_the_spools_colours() {
    let app = app(test_db().await).await;
    let dryer = add_dryer(&app, 2).await;
    let spool = add_spool(&app, "Green").await;
    let (status, body) = dry(&app, json!({ "spool_ids": [spool], "dryer_id": dryer })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body[0]["color_hexes"], json!(["#00FF00"]), "{body}");

    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    let run = &list[0]["drying"][0];
    assert_eq!(run["color_hex"], "#00FF00", "{run}");
    assert_eq!(run["color_hexes"], json!(["#00FF00"]), "{run}");
    assert_eq!(run["color_name"], "Green", "{run}");
    assert!(run.get("multi_color").is_some(), "{run}");
    assert!(run.get("finish").is_some(), "{run}");
}
