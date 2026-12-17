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
    for (i, ended) in [false, false, true].into_iter().enumerate() {
        let spool = Uuid::new_v4();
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

    rollcall::db::migrate(&pool).await.unwrap();

    let dryers: Vec<(Uuid, Uuid, String, i32)> = pool
        .all(q("SELECT id, owner_id, name, slots FROM dryers"))
        .await
        .unwrap();
    assert_eq!(dryers, [(dryer, me, "Sunlu S4".to_string(), 2)]);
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
