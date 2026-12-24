//! Maintenance per printer: tasks every so many print hours or days, the
//! log of what was done, and telling when a task is due.

use super::equipment::token_for;
use super::*;
use chrono::Duration;
use rollcall::db::q;

/// A print `printer` logged `hours_ago` hours ago that ran for `hours`.
async fn printed(pool: &Db, owner: uuid::Uuid, printer: &str, hours_ago: i64, hours: i32) {
    let id = rollcall::db::new_id();
    let at = rollcall::db::now() - Duration::hours(hours_ago);
    pool.run(
        q("INSERT INTO prints \
           (id, owner_id, name, fingerprint, outcome, created_at, finished_at, printer_id, duration_s) \
           VALUES ($1, $2, 'Bracket', $3, 'success', $4, $4, $5, $6)")
        .bind(id)
        .bind(owner)
        .bind(format!("printer:test:{id}"))
        .bind(at)
        .bind(printer.parse::<uuid::Uuid>().unwrap())
        .bind(hours * 3600),
    )
    .await
    .unwrap();
}

/// Moves when a task was added back by `ago`, as if it was added then.
async fn added_ago(pool: &Db, task: &str, ago: Duration) {
    pool.run(
        q("UPDATE maintenance_tasks SET created_at = $2 WHERE id = $1")
            .bind(task.parse::<uuid::Uuid>().unwrap())
            .bind(rollcall::db::now() - ago),
    )
    .await
    .unwrap();
}

async fn new_printer(app: &Router, name: &str) -> String {
    let (status, p) = call(
        app,
        Method::POST,
        "/printers",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    p["id"].as_str().unwrap().to_string()
}

async fn new_task(app: &Router, printer: &str, body: Value) -> Value {
    let (status, t) = call(
        app,
        Method::POST,
        &format!("/printers/{printer}/maintenance/tasks"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{t}");
    t
}

async fn task_of(app: &Router, printer: &str, id: &str) -> Value {
    let (status, all) = call(
        app,
        Method::GET,
        &format!("/printers/{printer}/maintenance/tasks"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all}");
    all.as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .cloned()
        .expect("the task")
}

#[tokio::test]
async fn maintenance_tasks_are_checked() {
    let pool = test_db().await;
    let app = app(pool).await;
    let x1 = new_printer(&app, "X1C").await;
    let path = format!("/printers/{x1}/maintenance/tasks");
    for bad in [
        json!({ "name": "Lubricate" }),
        json!({ "name": "Lubricate", "every_hours": null, "every_days": null }),
        json!({ "name": "Lubricate", "every_hours": 0 }),
        json!({ "name": "Lubricate", "every_days": -3 }),
        json!({ "name": "  ", "every_hours": 200 }),
        json!({ "name": "x".repeat(201), "every_hours": 200 }),
    ] {
        let (status, body) = call(&app, Method::POST, &path, Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let t = new_task(
        &app,
        &x1,
        json!({ "name": " Lubricate the Z rods ", "every_hours": 200, "every_days": 90,
                "notes": "Super lube" }),
    )
    .await;
    assert_eq!(t["name"], "Lubricate the Z rods");
    assert_eq!(t["printer_id"], x1.as_str());
    assert_eq!(t["printer_name"], "X1C");
    assert_eq!(t["every_hours"], 200);
    assert_eq!(t["every_days"], 90);
    assert_eq!(t["notes"], "Super lube");
    assert!(t["last_done_at"].is_null());
    assert_eq!(t["hours_since"], 0.0);
    assert_eq!(t["days_since"], 0);
    assert_eq!(t["due"], false);
    assert_eq!(t["due_soon"], false);

    // Changed: days only.
    let id = t["id"].as_str().unwrap();
    let (status, t) = call(
        &app,
        Method::PUT,
        &format!("{path}/{id}"),
        Some(json!({ "name": "Lubricate the Z rods", "every_days": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert!(t["every_hours"].is_null());
    assert_eq!(t["every_days"], 60);
    assert!(t["notes"].is_null());

    // All of them, across printers.
    let mk4 = new_printer(&app, "MK4").await;
    new_task(
        &app,
        &mk4,
        json!({ "name": "Clean the bed", "every_days": 7 }),
    )
    .await;
    let (_, all) = call(&app, Method::GET, "/maintenance/tasks", None).await;
    let names: Vec<_> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["printer_name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["MK4", "X1C"], "{all}");
    let (_, one) = call(&app, Method::GET, &path, None).await;
    assert_eq!(one.as_array().unwrap().len(), 1);

    // A task on another printer can't be changed through this one.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{mk4}/maintenance/tasks/{id}"),
        Some(json!({ "name": "Moved", "every_days": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleted with its printer.
    let (status, _) = call(&app, Method::DELETE, &format!("/printers/{x1}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, all) = call(&app, Method::GET, "/maintenance/tasks", None).await;
    assert_eq!(all.as_array().unwrap().len(), 1, "{all}");
}

#[tokio::test]
async fn maintenance_comes_due_by_hours_or_days() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st, "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let x1 = new_printer(&app, "X1C").await;
    let mk4 = new_printer(&app, "MK4").await;

    // By hours: the printer's own prints since it was added count.
    let rods = new_task(
        &app,
        &x1,
        json!({ "name": "Lubricate the Z rods", "every_hours": 10 }),
    )
    .await;
    let rods = rods["id"].as_str().unwrap().to_string();
    added_ago(&pool, &rods, Duration::hours(48)).await;
    printed(&pool, me, &x1, 60, 50).await; // before it was added
    printed(&pool, me, &x1, 30, 5).await;
    printed(&pool, me, &x1, 20, 4).await;
    printed(&pool, me, &mk4, 10, 9).await; // the other printer
    let t = task_of(&app, &x1, &rods).await;
    assert_eq!(t["hours_since"], 9.0, "{t}");
    assert_eq!(t["days_since"], 2);
    assert_eq!(t["due"], false);
    assert_eq!(t["due_soon"], true, "90% of 10 h");
    printed(&pool, me, &x1, 1, 2).await;
    let t = task_of(&app, &x1, &rods).await;
    assert_eq!(t["hours_since"], 11.0);
    assert_eq!(t["due"], true);
    assert_eq!(t["due_soon"], false);
    assert_eq!(t["due_reason"], "11 of 10 h");

    // By days, whatever was printed.
    let bed = new_task(
        &app,
        &x1,
        json!({ "name": "Clean the bed", "every_days": 30 }),
    )
    .await;
    let bed = bed["id"].as_str().unwrap().to_string();
    added_ago(&pool, &bed, Duration::days(20)).await;
    let t = task_of(&app, &x1, &bed).await;
    assert_eq!(t["days_since"], 20);
    assert_eq!((&t["due"], &t["due_soon"]), (&json!(false), &json!(false)));
    added_ago(&pool, &bed, Duration::days(28)).await;
    let t = task_of(&app, &x1, &bed).await;
    assert_eq!((&t["due"], &t["due_soon"]), (&json!(false), &json!(true)));
    added_ago(&pool, &bed, Duration::days(31)).await;
    let t = task_of(&app, &x1, &bed).await;
    assert_eq!(t["due"], true);
    assert_eq!(t["due_reason"], "31 of 30 days");

    // Whichever comes first: days here, with few hours.
    let belts = new_task(
        &app,
        &x1,
        json!({ "name": "Check the belts", "every_hours": 500, "every_days": 7 }),
    )
    .await;
    let belts = belts["id"].as_str().unwrap().to_string();
    added_ago(&pool, &belts, Duration::days(8)).await;
    let t = task_of(&app, &x1, &belts).await;
    assert_eq!(t["hours_since"], 61.0, "every print in the 8 days: {t}");
    assert_eq!(t["due"], true);
    assert_eq!(t["due_reason"], "8 of 7 days");
    // And hours here, well inside the days.
    let (_, t) = call(
        &app,
        Method::PUT,
        &format!("/printers/{x1}/maintenance/tasks/{belts}"),
        Some(json!({ "name": "Check the belts", "every_hours": 50, "every_days": 365 })),
    )
    .await;
    assert_eq!(t["due"], true, "{t}");
    assert_eq!(t["due_reason"], "61 of 50 h");

    // Done: logged, and counted again from then.
    let (status, t) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{rods}/done"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert!(t["last_done_at"].is_string());
    assert_eq!(t["hours_since"], 0.0);
    assert_eq!(t["days_since"], 0);
    assert_eq!(t["due"], false);
    // Done a day ago, said afterwards: the print since counts.
    let (status, t) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{bed}/done"),
        Some(json!({
            "note": "Dish soap",
            "done_at": rollcall::db::now() - Duration::hours(25)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert_eq!(t["hours_since"], 6.0, "the prints of the last day");
    assert_eq!(t["days_since"], 1);
    assert_eq!(t["due"], false);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{bed}/done"),
        Some(json!({ "done_at": rollcall::db::now() + Duration::hours(2) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not in the future");
    let (_, log) = call(
        &app,
        Method::GET,
        &format!("/printers/{x1}/maintenance/log"),
        None,
    )
    .await;
    let log = log.as_array().unwrap();
    assert_eq!(log.len(), 2, "{log:?}");
    // Newest first, by when it was done.
    assert_eq!(log[0]["task_id"], rods.as_str());
    assert_eq!(log[0]["task_name"], "Lubricate the Z rods");
    assert!(log[0]["note"].is_null());
    assert_eq!(log[1]["task_name"], "Clean the bed");
    assert_eq!(log[1]["note"], "Dish soap");

    // The newest entry counts, even when an older one is written later.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{rods}/done"),
        Some(json!({ "done_at": rollcall::db::now() - Duration::days(10) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = task_of(&app, &x1, &rods).await;
    assert_eq!(t["hours_since"], 0.0, "{t}");
    // Taking an entry back counts from the one before it.
    let (_, log) = call(
        &app,
        Method::GET,
        &format!("/printers/{x1}/maintenance/log"),
        None,
    )
    .await;
    let newest = log[0]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/printers/{x1}/maintenance/log/{newest}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let t = task_of(&app, &x1, &rods).await;
    assert_eq!(t["days_since"], 10, "{t}");
    assert_eq!(t["due"], true);
}

#[tokio::test]
async fn the_maintenance_log_takes_free_form_entries() {
    let pool = test_db().await;
    let app = app(pool).await;
    let x1 = new_printer(&app, "X1C").await;
    let mk4 = new_printer(&app, "MK4").await;
    let path = format!("/printers/{x1}/maintenance/log");

    let (status, _) = call(&app, Method::POST, &path, Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "it needs a note");
    let (status, _) = call(&app, Method::POST, &path, Some(json!({ "note": "  " }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, e) = call(
        &app,
        Method::POST,
        &path,
        Some(json!({ "note": "Replaced the belt" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    assert_eq!(e["note"], "Replaced the belt");
    assert_eq!(e["printer_id"], x1.as_str());
    assert!(e["task_id"].is_null());
    assert!(e["equipment_id"].is_null());
    assert!(e["done_at"].is_string());
    let (status, older) = call(
        &app,
        Method::POST,
        &path,
        Some(json!({
            "note": "Tightened the bed screws",
            "done_at": rollcall::db::now() - Duration::days(3)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{older}");

    let (_, log) = call(&app, Method::GET, &path, None).await;
    let notes: Vec<_> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["note"].as_str().unwrap())
        .collect();
    assert_eq!(notes, ["Replaced the belt", "Tightened the bed screws"]);
    // Each printer has its own log.
    let (_, theirs) = call(
        &app,
        Method::GET,
        &format!("/printers/{mk4}/maintenance/log"),
        None,
    )
    .await;
    assert_eq!(theirs, json!([]));

    // A task's entry through the log, and the task gone: its entry keeps the name.
    let t = new_task(
        &app,
        &x1,
        json!({ "name": "Clean the nozzle", "every_days": 14 }),
    )
    .await;
    let tid = t["id"].as_str().unwrap();
    let (status, e) = call(
        &app,
        Method::POST,
        &path,
        Some(json!({ "task_id": tid, "note": "Brass brush" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    assert_eq!(e["task_name"], "Clean the nozzle");
    // Another printer's task isn't one of this printer's.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/printers/{mk4}/maintenance/log"),
        Some(json!({ "task_id": tid })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/printers/{x1}/maintenance/tasks/{tid}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, log) = call(&app, Method::GET, &path, None).await;
    assert_eq!(log[0]["note"], "Clean the nozzle: Brass brush", "{log}");
    assert!(log[0]["task_id"].is_null());
}

#[tokio::test]
async fn a_wear_reset_is_logged() {
    let pool = test_db().await;
    let app = app(pool).await;
    let x1 = new_printer(&app, "X1C").await;
    let (_, nozzle) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({
            "category": "accessory", "kind": "nozzle", "name": "Brass 0.4",
            "printer_id": x1, "installed": true
        })),
    )
    .await;
    let nozzle = nozzle["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/equipment/{nozzle}/wear/reset"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let path = format!("/printers/{x1}/maintenance/log");
    let (_, log) = call(&app, Method::GET, &path, None).await;
    assert_eq!(log.as_array().unwrap().len(), 1, "{log}");
    assert_eq!(log[0]["equipment_id"], nozzle.as_str());
    assert_eq!(log[0]["equipment_name"], "Brass 0.4");
    assert!(log[0]["task_id"].is_null());
    assert!(log[0]["note"].is_null());

    // One tied to no printer has no log to go in.
    let (_, loose) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "kind": "nozzle", "name": "Loose" })),
    )
    .await;
    let loose = loose["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/equipment/{loose}/wear/reset"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, log) = call(&app, Method::GET, &path, None).await;
    assert_eq!(log.as_array().unwrap().len(), 1);

    // The part gone, its entry stays with its name.
    let (status, _) = call(&app, Method::DELETE, &format!("/equipment/{nozzle}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, log) = call(&app, Method::GET, &path, None).await;
    assert!(log[0]["equipment_id"].is_null(), "{log}");
    assert_eq!(log[0]["note"], "Replaced Brass 0.4");
}

#[tokio::test]
async fn maintenance_is_your_own_and_view_only_accounts_change_nothing() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let x1 = new_printer(&app, "X1C").await;
    let t = new_task(
        &app,
        &x1,
        json!({ "name": "Lubricate", "every_hours": 200 }),
    )
    .await;
    let tid = t["id"].as_str().unwrap().to_string();
    let (_, e) = call(
        &app,
        Method::POST,
        &format!("/printers/{x1}/maintenance/log"),
        Some(json!({ "note": "Belt" })),
    )
    .await;
    let eid = e["id"].as_str().unwrap().to_string();
    let task = json!({ "name": "Mine now", "every_hours": 1 });
    let writes = [
        (
            Method::POST,
            format!("/printers/{x1}/maintenance/tasks"),
            Some(task.clone()),
        ),
        (
            Method::PUT,
            format!("/printers/{x1}/maintenance/tasks/{tid}"),
            Some(task.clone()),
        ),
        (
            Method::DELETE,
            format!("/printers/{x1}/maintenance/tasks/{tid}"),
            None,
        ),
        (
            Method::POST,
            format!("/printers/{x1}/maintenance/log"),
            Some(json!({ "note": "Theirs" })),
        ),
        (
            Method::DELETE,
            format!("/printers/{x1}/maintenance/log/{eid}"),
            None,
        ),
        (
            Method::POST,
            format!("/maintenance/tasks/{tid}/done"),
            Some(json!({})),
        ),
    ];

    // Someone else's printer isn't there for another account.
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    for uri in [
        format!("/printers/{x1}/maintenance/tasks"),
        format!("/printers/{x1}/maintenance/log"),
    ] {
        let (status, _) = call(&bob, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    for (method, uri, body) in &writes {
        let (status, body) = call(&bob, method.clone(), uri, body.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}: {body}");
    }
    let (_, theirs) = call(&bob, Method::GET, "/maintenance/tasks", None).await;
    assert_eq!(theirs, json!([]));

    // A view-only account changes nothing.
    let viewer = token_for(st.clone(), "vic", rollcall::models::Role::Viewer).await;
    for (method, uri, body) in &writes {
        let (status, body) = call(&viewer, method.clone(), uri, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {body}");
        assert_eq!(body["error"]["code"], "view_only");
    }
    let (status, _) = call(&viewer, Method::GET, "/maintenance/tasks", None).await;
    assert_eq!(status, StatusCode::OK);

    // All still there for its owner.
    let t = task_of(&app, &x1, &tid).await;
    assert_eq!(t["name"], "Lubricate");
    let (_, log) = call(
        &app,
        Method::GET,
        &format!("/printers/{x1}/maintenance/log"),
        None,
    )
    .await;
    assert_eq!(log.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_due_maintenance_task_is_told_once() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url,
            "on_low_stock": false, "on_print_pending": false, "on_drying_due": false,
            "events": ["maintenance_due"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let sent = || -> Vec<Value> { got.lock().unwrap().iter().map(|g| g.1.clone()).collect() };

    let x1 = new_printer(&app, "X1C").await;
    let t = new_task(
        &app,
        &x1,
        json!({ "name": "Lubricate the Z rods", "every_hours": 10 }),
    )
    .await;
    let tid = t["id"].as_str().unwrap().to_string();
    added_ago(&pool, &tid, Duration::hours(48)).await;
    printed(&pool, me, &x1, 30, 9).await;
    st.notify.scan(me).await.unwrap();
    assert!(sent().is_empty(), "only due soon: {:?}", sent());

    // Due: told once, however often it's looked at.
    printed(&pool, me, &x1, 20, 2).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = sent();
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0]["event"], "maintenance_due");
        assert_eq!(got[0]["title"], "A maintenance task is due");
        assert_eq!(got[0]["message"], "X1C: Lubricate the Z rods: 11 of 10 h");
        assert_eq!(got[0]["items"][0]["kind"], "maintenance_task");
        assert_eq!(got[0]["items"][0]["id"], tid.as_str());
        assert_eq!(got[0]["items"][0]["name"], "X1C: Lubricate the Z rods");
        assert_eq!(got[0]["items"][0]["detail"], "11 of 10 h");
        assert_eq!(got[0]["url"], "http://rollcall.test/equipment");
    }

    // Done: nothing new. Due again later: told again.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{tid}/done"),
        Some(json!({ "done_at": rollcall::db::now() - Duration::hours(10) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    st.notify.scan(me).await.unwrap();
    assert_eq!(sent().len(), 1);
    printed(&pool, me, &x1, 5, 12).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    let got = sent();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[1]["items"][0]["detail"], "12 of 10 h");
}
