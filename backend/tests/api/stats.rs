//! Costs, usage and statistics: power, projects, rounding, and history that stays as it was (cost and usage snapshots, other use).

use super::*;

/// SQLite keeps NUMERIC values as floating point; the numbers the API shows
/// must still round like PostgreSQL's NUMERIC on every backend.
#[tokio::test]
async fn numbers_round_the_same_on_every_database() {
    let pool = test_db().await;
    let app = app(pool).await;
    for (color, weight) in [("Black", 1000.0), ("White", 5.0)] {
        let mut body = new_spool(color, "#000000", weight);
        body["initial_weight_g"] = json!(1000);
        let (status, _) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    // 1005 g is 1.005 kg, which rounds up.
    assert_eq!(stats["remaining_kg"], 1.01);

    let mut body = new_spool("Grey", "#808080", 100.0);
    body["initial_weight_g"] = json!(300);
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(spool["remaining_pct"], 33.3);
    let id = spool["id"].as_str().unwrap();
    // 0.1 + 0.2 is not 0.3 in floating point.
    for delta in [-0.1, -0.2] {
        call(
            &app,
            Method::POST,
            &format!("/spools/{id}/weight"),
            Some(json!({ "kind": "quick_adjust", "delta_g": delta })),
        )
        .await;
    }
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(spool["remaining_weight_g"], 99.7);
    assert_eq!(spool["remaining_pct"], 33.2);
}

#[tokio::test]
async fn power_costs_and_planned_filaments() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;

    // Electricity at 0.30 a kWh, and a default printer drawing 200 W.
    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(settings["electricity_rate"], Value::Null);
    let mut body = settings.clone();
    body["electricity_rate"] = json!(-1);
    let (status, _) = call(&app, Method::PUT, "/settings", Some(body.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Five decimal places, as a bill gives them, are kept.
    body["electricity_rate"] = json!(0.10263);
    let (status, kept) = call(&app, Method::PUT, "/settings", Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["electricity_rate"], 0.10263);
    body["electricity_rate"] = json!(0.3);
    let (status, settings) = call(&app, Method::PUT, "/settings", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["electricity_rate"], 0.3);
    let (status, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 200 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    assert_eq!(printer["power_w"], 200);

    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_filament = red["filament_id"].as_str().unwrap().to_string();
    put_in_printer(
        &app,
        printer["id"].as_str().unwrap(),
        0,
        red["id"].as_str().unwrap(),
    )
    .await;
    call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red_filament })),
    )
    .await;

    // The slicer's estimate is the print's time: 1.5 h at 200 W = 0.3 kWh = 0.09.
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")])
        + "; estimated printing time (normal mode) = 1h 30m\n";
    let (status, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["duration_s"], 5400);
    assert_eq!(print["power_cost"], 0.09);
    assert_eq!(print["power_currency"], "USD");
    let id = print["id"].as_str().unwrap().to_string();

    // A project; the print is in it and ran 3 h by hand.
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Clock" })),
    )
    .await;
    let pid = project["id"].as_str().unwrap().to_string();
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": 10800 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["power_cost"], 0.18);
    // Left out, the time stays.
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;
    assert_eq!(p["duration_s"], 10800);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": -5 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, project) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(project["hours"], 3.0);
    assert_eq!(project["power_cost"], 0.18);
    assert_eq!(project["power_currency"], "USD");
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["hours"], 3.0);
    assert_eq!(usage["totals"]["power_cost"], 0.18);

    // Plan 1 kg of red for the project: 100 g used, 800 g left, 100 g short.
    let plan = format!("/projects/{pid}/filaments");
    let (status, planned) = call(&app, Method::GET, &plan, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(planned, json!([]));
    let (status, planned) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 1000 }])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{planned}");
    assert_eq!(planned[0]["color_name"], "Red");
    assert_eq!(planned[0]["grams"], 1000.0);
    assert_eq!(planned[0]["used_g"], 100.0);
    assert_eq!(planned[0]["in_stock_g"], 800.0);
    assert_eq!(planned[0]["short_g"], 100.0);
    // Listed twice, no grams, or someone else's project: refused.
    let (status, _) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([
            { "filament_id": red_filament, "grams": 10 },
            { "filament_id": red_filament, "grams": 20 }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 0 }])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&bob, Method::GET, &plan, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&bob, Method::PUT, &plan, Some(json!([]))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Enough of it planned away: nothing short.
    let (_, planned) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 500 }])),
    )
    .await;
    assert_eq!(planned[0]["short_g"], 0.0);
    // An empty list clears it.
    let (_, planned) = call(&app, Method::PUT, &plan, Some(json!([]))).await;
    assert_eq!(planned, json!([]));

    // Taking the rate away changes no print already priced: it keeps what
    // it cost at the rate it was logged at. A print logged now has no cost.
    let (_, mut body) = call(&app, Method::GET, "/settings", None).await;
    body["electricity_rate"] = Value::Null;
    call(&app, Method::PUT, "/settings", Some(body)).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["duration_s"], 10800);
    assert_eq!(p["power_cost"], 0.18);
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "10")])
        + "; estimated printing time (normal mode) = 1h 0m\n";
    let (status, unpriced) = post_gcode(&app, "Washer.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{unpriced}");
    assert_eq!(unpriced["duration_s"], 3600);
    assert_eq!(unpriced["power_cost"], Value::Null);
    assert_eq!(unpriced["power_wh"], 200.0);

    // Two default printers can't break the prints list. PostgreSQL and
    // SQLite refuse the second one outright; MySQL and MariaDB have no rule
    // against it, so there it really happens here.
    let (status, second) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "A1", "power_w": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let _ = pool
        .run(rollcall::db::q("UPDATE printers SET is_default = true"))
        .await;
    let (status, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
}

#[tokio::test]
async fn projects_failed_prints_and_usage() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{id}/weight");
    for (name, grams) in [("Bracket", -42.5), ("Hinge", -20.0)] {
        let (status, _) = call(
            &app,
            Method::POST,
            &weight,
            Some(json!({ "kind": "print", "delta_g": grams, "print_name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let hinge = list[0]["id"].as_str().unwrap().to_string();
    let bracket = list[1]["id"].as_str().unwrap().to_string();
    assert_eq!(list[0]["outcome"], "success");
    assert_eq!(list[0]["project_id"], Value::Null);

    // A project; names are unique per account, ignoring case.
    let (status, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Shelf", "notes": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    assert_eq!(project["notes"], Value::Null);
    assert_eq!(project["print_count"], 0);
    let pid = project["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": " " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Put both prints in it; one failed.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{bracket}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["project_name"], "Shelf");
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed" })),
    )
    .await;
    assert_eq!(p["outcome"], "failed");
    assert_eq!(
        p["failure_reason"],
        Value::Null,
        "nothing is picked for you"
    );
    // Why it failed, with a note; left out, they stay.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({
            "project_id": pid,
            "outcome": "failed",
            "failure_reason": "adhesion",
            "failure_note": "  came off at layer 3  ",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["failure_reason"], "adhesion");
    assert_eq!(p["failure_note"], "came off at layer 3");
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed" })),
    )
    .await;
    assert_eq!(p["failure_reason"], "adhesion", "{p}");
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed", "failure_reason": "gremlins" })),
    )
    .await;
    assert!(status.is_client_error(), "{e}");
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed", "failure_note": "x".repeat(501) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    // A print that didn't fail has no reason.
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{bracket}"),
        Some(json!({ "project_id": pid, "outcome": "success", "failure_reason": "clog" })),
    )
    .await;
    assert_eq!(p["failure_reason"], Value::Null, "{p}");
    assert_eq!(p["failure_note"], Value::Null, "{p}");
    // Setting the same again is fine (MySQL calls that no change).
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Someone else's print, or a project that isn't yours, can't be used.
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": null, "outcome": "success" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, bobs) = call(&bob, Method::GET, "/projects", None).await;
    let bobs = bobs[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": bobs, "outcome": "failed" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The project adds up its prints.
    let (_, project) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(project["print_count"], 2);
    assert_eq!(project["failed_count"], 1);
    assert_eq!(project["grams"], 62.5);
    // 62.5 g of a 1000 g spool at 19.99.
    assert_eq!(project["costs"]["USD"], 1.25);
    let (_, only) = call(
        &app,
        Method::GET,
        &format!("/prints?project_id={pid}"),
        None,
    )
    .await;
    assert_eq!(only.as_array().unwrap().len(), 2);

    // Usage: totals, this month, by material and brand, failed waste.
    let (status, usage) = call(&app, Method::GET, "/stats/usage?months=3", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert_eq!(usage["totals"]["prints"], 2);
    assert_eq!(usage["totals"]["failed_prints"], 1);
    assert_eq!(usage["totals"]["grams"], 62.5);
    assert_eq!(usage["totals"]["failed_grams"], 20.0);
    assert_eq!(usage["totals"]["failed_costs"]["USD"], 0.4);
    let months = usage["months"].as_array().unwrap();
    assert_eq!(months.len(), 3);
    assert_eq!(months[2]["grams"], 62.5);
    assert_eq!(months[0]["grams"], 0.0);
    assert_eq!(usage["by_material"][0]["name"], "PETG");
    assert_eq!(usage["by_brand"][0]["prints"], 2);
    assert_eq!(usage["top_projects"][0]["name"], "Shelf");
    // Why prints failed, and how often each printer's prints failed.
    assert_eq!(
        usage["failure_reasons"],
        json!([{ "reason": "adhesion", "prints": 1, "grams": 20.0 }]),
    );
    assert_eq!(usage["by_printer"][0]["prints"], 2);
    assert_eq!(usage["by_printer"][0]["failed_prints"], 1);
    let (_, theirs) = call(&bob, Method::GET, "/stats/usage", None).await;
    assert_eq!(theirs["totals"]["prints"], 0);
    assert_eq!(theirs["months"].as_array().unwrap().len(), 12);

    // A month is a month on the reader's clock, which the page sends as
    // minutes ahead of UTC. Half past midnight UTC on the first is this
    // month in UTC and still last month an hour to the west.
    use chrono::Datelike;
    let now = chrono::Utc::now();
    let first = now
        .date_naive()
        .with_day(1)
        .unwrap()
        .and_hms_opt(0, 30, 0)
        .unwrap()
        .and_utc();
    pool.run(rollcall::db::q("UPDATE prints SET finished_at = $1").bind(first))
        .await
        .unwrap();
    let (_, utc) = call(&app, Method::GET, "/stats/usage?months=3", None).await;
    assert_eq!(utc["months"][2]["grams"], 62.5, "{utc}");
    let (_, same) = call(&app, Method::GET, "/stats/usage?months=3&tz=0", None).await;
    assert_eq!(same["months"], utc["months"]);
    let (status, west) = call(&app, Method::GET, "/stats/usage?months=3&tz=-60", None).await;
    assert_eq!(status, StatusCode::OK, "{west}");
    // In the first hour of a UTC month, "this month" out west is last month too.
    let wests_month = (now - chrono::Duration::hours(1)).month();
    let at = if wests_month == now.month() { 1 } else { 2 };
    assert_eq!(west["months"][at]["grams"], 62.5, "{west}");
    assert_eq!(west["totals"]["grams"], 62.5, "{west}");
    let (_, east) = call(&app, Method::GET, "/stats/usage?months=3&tz=600", None).await;
    // In the last ten hours of a UTC month, it is already next month there.
    let easts_month = (now + chrono::Duration::hours(10)).month();
    let at = if easts_month == now.month() { 2 } else { 1 };
    assert_eq!(east["months"][at]["grams"], 62.5, "{east}");
    for bad in ["841", "-900", "east"] {
        let uri = format!("/stats/usage?tz={bad}");
        let (status, body) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }

    // Renaming and archiving; deleting keeps the prints.
    let (status, renamed) = call(
        &app,
        Method::PUT,
        &format!("/projects/{pid}"),
        Some(json!({ "name": "Wall shelf", "archived": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["archived"], true);
    let (status, _) = call(&bob, Method::DELETE, &format!("/projects/{pid}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::DELETE, &format!("/projects/{pid}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["project_id"], Value::Null);
    assert_eq!(list[0]["outcome"], "failed");
}

/// An account with electricity at 0.30 a kWh and a default printer drawing
/// 200 W. Returns the printer's id.
async fn with_power(app: &Router) -> String {
    let (_, mut settings) = call(app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(0.3);
    let (status, _) = call(app, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, printer) = call(
        app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 200 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    printer["id"].as_str().unwrap().to_string()
}

/// A full 1 kg spool at `price`, with a slicer preset `preset` known to be
/// its filament. Returns the spool.
async fn priced_spool(app: &Router, color: &str, hex: &str, price: Value, preset: &str) -> Value {
    let mut body = new_spool(color, hex, 1000.0);
    body["purchase_price"] = price;
    let (status, spool) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    // In the printer, a slot of its own, so prints take from it.
    let (_, printers) = call(app, Method::GET, "/printers", None).await;
    if let Some(p) = printers.as_array().and_then(|a| a.first()) {
        let (_, all) = call(app, Method::GET, "/spools", None).await;
        let n = all["items"]
            .as_array()
            .or(all.as_array())
            .map_or(1, |a| a.len()) as i64;
        put_in_printer(
            app,
            p["id"].as_str().unwrap(),
            n - 1,
            spool["id"].as_str().unwrap(),
        )
        .await;
    }
    call(
        app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": preset, "filament_id": spool["filament_id"] })),
    )
    .await;
    spool
}

/// What `PUT /api/spools/{id}` takes, from a spool as it is, at `price`.
fn at_price(spool: &Value, price: Value) -> Value {
    json!({
        "filament_id": spool["filament_id"], "status": spool["status"],
        "initial_weight_g": spool["initial_weight_g"], "tare_weight_g": spool["tare_weight_g"],
        "currency": "USD", "spool_count": 1, "purchase_price": price
    })
}

#[tokio::test]
async fn past_prints_keep_what_they_cost() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = with_power(&app).await;
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Clock" })),
    )
    .await;
    let pid = project["id"].as_str().unwrap().to_string();

    // 100 g of a 20.00 kilo is 2.00; an hour at 200 W and 0.30 is 0.06.
    let hour = "; estimated printing time (normal mode) = 1h 0m\n";
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")]) + hour;
    let (status, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();
    let slot = &print["slots"][0];
    assert_eq!(slot["status"], "logged");
    assert_eq!(slot["cost"], 2.0);
    assert_eq!(slot["currency"], "USD");
    assert_eq!(slot["spool"]["cost"], 2.0, "the older field says the same");
    assert_eq!(slot["filament_id"], red["filament_id"]);
    assert_eq!(slot["used"]["brand_name"], red["brand_name"]);
    assert_eq!(slot["used"]["material_code"], "PETG");
    assert_eq!(slot["used"]["color_name"], "Red");
    assert_eq!(slot["used"]["color_hex"], red["color_hex"]);
    assert_eq!(print["power_cost"], 0.06);
    assert_eq!(print["power_wh"], 200.0);
    call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;

    // The price doubles, the rate doubles and the printer draws twice as
    // much: the print logged before costs what it did.
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(at_price(&red, json!(40))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["purchase_price"], 40.0);
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(0.6);
    call(&app, Method::PUT, "/settings", Some(settings)).await;
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}"),
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 400 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let kept = |p: &Value| {
        assert_eq!(p["slots"][0]["cost"], 2.0, "{p}");
        assert_eq!(p["power_cost"], 0.06, "{p}");
        assert_eq!(p["power_wh"], 200.0, "{p}");
    };
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    kept(&p);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["costs"]["USD"], 2.0);
    assert_eq!(usage["totals"]["power_cost"], 0.06);
    let (_, clock) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(clock["grams"], 100.0);
    assert_eq!(clock["costs"]["USD"], 2.0);
    assert_eq!(clock["power_cost"], 0.06);
    assert_eq!(clock["hours"], 1.0);

    // A print logged now is at today's price, rate and watts.
    let (_, second) = post_gcode(&app, "Gear-2.gcode", &gcode).await;
    assert_eq!(second["slots"][0]["cost"], 4.0);
    assert_eq!(second["power_cost"], 0.24);
    let second_id = second["id"].as_str().unwrap().to_string();

    // Undo empties what the slot kept; logged again it is at today's price.
    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    let slot = &undone["slots"][0];
    assert_eq!(slot["status"], "pending");
    for field in ["cost", "currency", "filament_id", "used"] {
        assert_eq!(slot[field], Value::Null, "{field}");
    }
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(
        usage["totals"]["costs"]["USD"], 4.0,
        "only the second print's"
    );
    // Its electricity stays: the print still ran.
    assert_eq!(undone["power_cost"], 0.06);
    let (status, again) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "spool_id": red_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["slots"][0]["cost"], 4.0);

    // A longer time takes more energy, at the watts and rate the print was
    // priced at (200 W and 0.30), not today's.
    let (_, longer) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": 7200 })),
    )
    .await;
    assert_eq!(longer["power_wh"], 400.0);
    assert_eq!(longer["power_cost"], 0.12);

    // The spool is deleted, then its filament: the prints still say what
    // they used and what it cost, and the stats still count it as PETG.
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, p) = call(&app, Method::GET, &format!("/prints/{second_id}"), None).await;
    let slot = &p["slots"][0];
    assert_eq!(slot["status"], "logged");
    assert_eq!(slot["spool"], Value::Null);
    assert_eq!(slot["spool_id"], Value::Null);
    assert_eq!(slot["cost"], 4.0);
    assert_eq!(slot["used"]["color_name"], "Red");
    assert_eq!(slot["filament_id"], red["filament_id"]);
    let _ = pool
        .run(rollcall::db::q("DELETE FROM slicer_profiles"))
        .await;
    pool.run(
        rollcall::db::q("DELETE FROM filaments WHERE id = $1")
            .bind(uuid::Uuid::parse_str(red["filament_id"].as_str().unwrap()).unwrap()),
    )
    .await
    .unwrap();
    let (_, p) = call(&app, Method::GET, &format!("/prints/{second_id}"), None).await;
    assert_eq!(p["slots"][0]["used"]["brand_name"], red["brand_name"]);
    assert_eq!(p["slots"][0]["cost"], 4.0);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["grams"], 200.0);
    assert_eq!(usage["totals"]["costs"]["USD"], 8.0);
    assert_eq!(usage["by_material"][0]["name"], "PETG");
    assert_eq!(usage["by_material"][0]["costs"]["USD"], 8.0);
    assert_eq!(usage["by_brand"][0]["name"], red["brand_name"]);
    assert_eq!(usage["totals"]["power_cost"], 0.36, "0.12 and 0.24");
    let (_, clock) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(clock["costs"]["USD"], 4.0);
    let (_, all) = call(&app, Method::GET, "/projects", None).await;
    assert_eq!(all[0]["costs"]["USD"], 4.0);
    assert_eq!(all[0]["power_cost"], 0.12);
}

#[tokio::test]
async fn a_price_or_rate_entered_later_fills_what_had_none() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // No rate, no watts and no price yet.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Mini", "is_default": true })),
    )
    .await;
    let spool = priced_spool(&app, "Scarlet", "#ff0000", Value::Null, "Scarlet PETG").await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let gcode =
        orca_gcode(&[("Scarlet PETG", "50")]) + "; estimated printing time (normal mode) = 2h 0m\n";
    let (_, print) = post_gcode(&app, "Hook.gcode", &gcode).await;
    let id = print["id"].as_str().unwrap().to_string();
    assert_eq!(print["slots"][0]["cost"], Value::Null);
    assert_eq!(print["slots"][0]["used"]["color_name"], "Scarlet");
    assert_eq!(print["power_cost"], Value::Null);
    assert_eq!(print["power_wh"], Value::Null);

    // The price is entered: the print gets its cost. Changed afterwards,
    // the cost stays.
    let edit = |price: Value| {
        at_price(
            &json!({ "filament_id": spool["filament_id"], "status": "active",
                     "initial_weight_g": 1000, "tare_weight_g": 250 }),
            price,
        )
    };
    let uri = format!("/spools/{spool_id}");
    let (status, e) = call(&app, Method::PUT, &uri, Some(edit(json!(30)))).await;
    assert_eq!(status, StatusCode::OK, "{e}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], 1.5);
    assert_eq!(p["slots"][0]["currency"], "USD");
    call(&app, Method::PUT, &uri, Some(edit(json!(60)))).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], 1.5);

    // The printer's watts, then the rate: priced once both are known, and
    // not again when they change.
    let pid = printer["id"].as_str().unwrap();
    let watts = |w: i64| json!({ "name": "Mini", "is_default": true, "power_w": w });
    call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}"),
        Some(watts(100)),
    )
    .await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_wh"], 200.0);
    assert_eq!(p["power_cost"], Value::Null);
    let rate = |r: f64| {
        let app = app.clone();
        async move {
            let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
            settings["electricity_rate"] = json!(r);
            call(&app, Method::PUT, "/settings", Some(settings)).await;
        }
    };
    rate(0.5).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_cost"], 0.1);
    rate(5.0).await;
    call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}"),
        Some(watts(1000)),
    )
    .await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_cost"], 0.1);
    assert_eq!(p["power_wh"], 200.0);
}

#[tokio::test]
async fn older_history_gets_its_costs_once() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    with_power(&app).await;
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{red_id}/weight");
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")])
        + "; estimated printing time (normal mode) = 1h 0m\n";
    let (_, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    let id = print["id"].as_str().unwrap().to_string();
    // A print that was undone and logged again leaves an "Undo print"
    // correction in the weight history: that isn't other use.
    call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "spool_id": red_id })),
    )
    .await;
    // And a quick deduct, which is.
    let (status, _) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // As a database from before these were kept: nothing written down.
    let forget = async || {
        for sql in [
            "UPDATE print_slots SET filament_id = NULL, brand_name = NULL, material_code = NULL, \
             color_name = NULL, spool_color_hex = NULL, cost = NULL, currency = NULL",
            "UPDATE prints SET power_w = NULL, power_rate = NULL, power_wh = NULL, \
             power_cost = NULL, power_currency = NULL",
            "DELETE FROM other_use",
        ] {
            pool.run(rollcall::db::q(sql)).await.unwrap();
        }
    };
    forget().await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], Value::Null);
    assert_eq!(p["power_cost"], Value::Null);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["other_grams"], 0.0);
    assert_eq!(usage["by_material"][0]["name"], "Unknown");

    // Starting up fills them from what is there today.
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    let filled = async || {
        let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
        assert_eq!(p["slots"][0]["cost"], 2.0, "{p}");
        assert_eq!(p["slots"][0]["used"]["color_name"], "Red");
        assert_eq!(p["slots"][0]["filament_id"], red["filament_id"]);
        assert_eq!(p["power_cost"], 0.06);
        assert_eq!(p["power_wh"], 200.0);
        let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
        assert_eq!(usage["totals"]["grams"], 100.0);
        assert_eq!(usage["totals"]["costs"]["USD"], 2.0);
        assert_eq!(
            usage["totals"]["other_grams"], 30.0,
            "the quick deduct, once"
        );
        assert_eq!(usage["totals"]["other_costs"]["USD"], 0.6);
        assert_eq!(usage["by_material"][0]["name"], "PETG");
        let rows: i64 = pool
            .scalar(rollcall::db::q("SELECT count(*) FROM other_use"))
            .await
            .unwrap();
        assert_eq!(rows, 1);
    };
    filled().await;

    // Starting up again, after prices changed, changes nothing.
    call(
        &app,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(at_price(
            &json!({ "filament_id": red["filament_id"], "status": "active",
                     "initial_weight_g": 1000, "tare_weight_g": 250 }),
            json!(99),
        )),
    )
    .await;
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(9);
    call(&app, Method::PUT, "/settings", Some(settings)).await;
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    filled().await;
}

#[tokio::test]
async fn weigh_ins_and_deducts_count_as_other_use() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // 1 kg at 20.00 on a 250 g spool.
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{red_id}/weight");
    let other = async || {
        let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
        usage
    };
    let adjust = async |body: Value| {
        let (status, change) = call(&app, Method::POST, &weight, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{change}");
        change
    };

    // A logged print takes 100 g. Weighed right after, the scale says 10 g
    // less than Rollcall thought: other use is those 10 g, not 110.
    let (_, print) = post_gcode(
        &app,
        "Gear.gcode",
        &orca_gcode(&[("Red PETG (Rollcall)", "100")]),
    )
    .await;
    assert_eq!(print["slots"][0]["status"], "logged");
    adjust(json!({ "kind": "weigh_in", "gross_reading_g": 1140 })).await;
    let usage = other().await;
    assert_eq!(usage["totals"]["grams"], 100.0);
    assert_eq!(usage["totals"]["other_grams"], 10.0);
    assert_eq!(usage["totals"]["other_costs"]["USD"], 0.2);
    assert_eq!(usage["totals"]["prints"], 1);

    // A quick deduct and "set remaining" count too.
    let deduct = adjust(json!({ "kind": "quick_adjust", "delta_g": -50 })).await;
    adjust(json!({ "kind": "correction", "delta_g": -40, "note": "Set on the spool page" })).await;
    assert_eq!(other().await["totals"]["other_grams"], 100.0);
    // Undoing the quick deduct takes it back out.
    adjust(json!({
        "kind": "correction", "delta_g": 50, "note": "Undo event",
        "undoes": deduct["event"]["id"]
    }))
    .await;
    assert_eq!(other().await["totals"]["other_grams"], 50.0);
    // A scale's reading, through its own address: 20 g less again.
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": red_id, "weight_g": 1080 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spool"]["remaining_weight_g"], 830.0);
    let usage = other().await;
    assert_eq!(usage["totals"]["other_grams"], 70.0);
    assert_eq!(usage["totals"]["other_costs"]["USD"], 1.4);
    // Its own share, by month, material and brand, next to the print's.
    let month = usage["months"].as_array().unwrap().last().unwrap();
    assert_eq!(month["grams"], 100.0);
    assert_eq!(month["other_grams"], 70.0);
    let petg = &usage["by_material"][0];
    assert_eq!(petg["name"], "PETG");
    assert_eq!(petg["grams"], 100.0);
    assert_eq!(petg["other_grams"], 70.0);
    assert_eq!(petg["prints"], 1);
    assert_eq!(usage["by_brand"][0]["other_grams"], 70.0);
    assert_eq!(usage["by_printer"][0]["other_grams"], 0.0);

    // Undoing the print gives its 100 g back: that is the print's, and
    // other use is as it was.
    let id = print["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    let usage = other().await;
    assert_eq!(usage["totals"]["grams"], 0.0);
    assert_eq!(usage["totals"]["other_grams"], 70.0);

    // A second spool weighed in heavier than Rollcall thought: no use, and
    // it takes nothing away from the first spool's.
    let blue = priced_spool(&app, "Blue", "#0000ff", json!(20), "Blue PETG").await;
    let blue_id = blue["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue_id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 1270 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other().await["totals"]["other_grams"], 70.0);

    // Deleting the spool keeps what it used in the stats.
    call(&app, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    let usage = other().await;
    assert_eq!(usage["totals"]["other_grams"], 70.0);
    assert_eq!(usage["by_material"][0]["other_grams"], 70.0);

    // Someone else sees none of it.
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, theirs) = call(&bob, Method::GET, "/stats/usage", None).await;
    assert_eq!(theirs["totals"]["other_grams"], 0.0);
}

/// The value panel: price times the share left, per currency, own spools in
/// stock only; spools without a price are counted apart.
#[tokio::test]
async fn value_left_is_the_price_times_the_share_left() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut half = new_spool("Black", "#000000", 500.0);
    half["initial_weight_g"] = json!(1000);
    half["purchase_price"] = json!(20);
    half["currency"] = json!("USD");
    let mut full = new_spool("White", "#ffffff", 1000.0);
    full["initial_weight_g"] = json!(1000);
    full["purchase_price"] = json!(15.5);
    full["currency"] = json!("USD");
    let mut euro = new_spool("Red", "#ff0000", 250.0);
    euro["initial_weight_g"] = json!(1000);
    euro["purchase_price"] = json!(30);
    euro["currency"] = json!("EUR");
    let mut unpriced = new_spool("Blue", "#0000ff", 800.0);
    unpriced["purchase_price"] = Value::Null;
    for body in [half, full, euro, unpriced] {
        let (status, made) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["value_left"],
        json!([
            { "currency": "USD", "amount": 25.5 },
            { "currency": "EUR", "amount": 7.5 }
        ])
    );
    assert_eq!(stats["unpriced_spools"], 1);
}

/// Where you've got things from is suggested back, once each, most used first.
#[tokio::test]
async fn stores_you_have_used_are_suggested_once_each() {
    let pool = test_db().await;
    let app = app(pool).await;
    for (color, vendor) in [
        ("Black", Some("Micro Center")),
        ("White", Some(" micro center ")),
        ("Red", Some("Amazon")),
        ("Blue", None),
    ] {
        let mut body = new_spool(color, "#000000", 1000.0);
        body["vendor"] = json!(vendor);
        let (status, made) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }
    let (status, made) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "equipment", "kind": "Nozzle", "name": "0.4 hardened", "acquired_from": "Bambu Lab" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, stores) = call(&app, Method::GET, "/stats/stores", None).await;
    assert_eq!(stores, json!(["Micro Center", "Amazon", "Bambu Lab"]));
}

/// Logs a print of `slots` (preset, grams) named `name` from the slicer, then
/// puts any slot the slicer left unmatched on `spool`, sets its outcome and
/// time, and its model when given. Returns its id.
async fn record_print(
    app: &Router,
    spool: &str,
    name: &str,
    slots: &[(&str, &str)],
    outcome: &str,
    duration_s: Option<i64>,
    model: Option<&str>,
) -> String {
    let (status, print) = post_gcode(app, name, &orca_gcode(slots)).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();
    // A second slot's blue doesn't match the red spool: pick it by hand.
    for slot in print["slots"].as_array().unwrap() {
        if slot["status"] == "pending" {
            let (status, p) = call(
                app,
                Method::PUT,
                &format!("/prints/{id}/slots/{}", slot["slot"]),
                Some(json!({ "spool_id": spool })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{p}");
        }
    }
    let (status, p) = call(
        app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "outcome": outcome, "duration_s": duration_s })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    if let Some(model) = model {
        let (status, p) = call(
            app,
            Method::PUT,
            &format!("/prints/{id}/model"),
            Some(json!({ "model_id": model })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{p}");
    }
    id
}

#[tokio::test]
async fn records_count_successful_prints_only() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = with_power(&app).await;
    let spool = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PLA (Rollcall)").await;
    let spool = spool["id"].as_str().unwrap().to_string();
    let red = "Red PLA (Rollcall)";

    // Nothing printed: the records are there, and empty.
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    let records = usage["records"].as_object().expect("records");
    for key in [
        "most_printed_model",
        "favorite_filament",
        "longest_print",
        "shortest_print",
        "most_filament",
        "least_filament",
    ] {
        assert_eq!(records[key], Value::Null, "{key}");
    }

    let model = |name: &'static str| {
        let app = app.clone();
        async move {
            let stl = format!("solid {name}\nendsolid {name}\n");
            let file = format!("{name}.stl");
            let (status, m) =
                post_files(&app, "/models", &[], &[(file.as_str(), stl.as_bytes())]).await;
            assert_eq!(status, StatusCode::CREATED, "{m}");
            m["id"].as_str().unwrap().to_string()
        }
    };
    let dragon = model("Dragon").await;
    let huge = model("Huge").await;

    let dragon_print = record_print(
        &app,
        &spool,
        "Dragon",
        &[(red, "100")],
        "success",
        Some(10800),
        Some(&dragon),
    )
    .await;
    // Prints from the slicer have no printer of their own: this one ran on the X1C.
    pool.run(
        rollcall::db::q("UPDATE prints SET printer_id = $1 WHERE id = $2")
            .bind(uuid::Uuid::parse_str(&printer).unwrap())
            .bind(uuid::Uuid::parse_str(&dragon_print).unwrap()),
    )
    .await
    .unwrap();
    // Two slots of the same filament: one print, 5 g.
    record_print(
        &app,
        &spool,
        "Tag",
        &[(red, "2"), (red, "3")],
        "success",
        Some(600),
        Some(&dragon),
    )
    .await;
    // No time: not the longest or shortest, but it took filament.
    record_print(&app, &spool, "Box", &[(red, "40")], "success", None, None).await;
    // Failed: holds no record, however big.
    record_print(
        &app,
        &spool,
        "Huge",
        &[(red, "300")],
        "failed",
        Some(20000),
        Some(&huge),
    )
    .await;

    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    let r = &usage["records"];
    assert_eq!(r["most_printed_model"]["name"], "Dragon");
    assert_eq!(r["most_printed_model"]["id"], dragon.as_str());
    assert_eq!(r["most_printed_model"]["prints"], 2);
    assert_eq!(r["longest_print"]["name"], "Dragon");
    assert_eq!(r["longest_print"]["duration_s"], 10800);
    assert_eq!(r["longest_print"]["printer_name"], "X1C");
    assert_eq!(r["longest_print"]["model_id"], dragon.as_str());
    assert_eq!(r["shortest_print"]["name"], "Tag");
    assert_eq!(r["most_filament"]["name"], "Dragon");
    assert_eq!(r["most_filament"]["grams"], 100.0);
    assert_eq!(r["least_filament"]["name"], "Tag");
    assert_eq!(r["least_filament"]["grams"], 5.0);
    // The three successful prints: 100 + 5 + 40 g, the two-slot one once.
    let fav = &r["favorite_filament"];
    assert_eq!(fav["grams"], 145.0);
    assert_eq!(fav["prints"], 3);
    assert!(fav["name"].as_str().unwrap().contains("Red"), "{fav}");
    assert!(fav["filament_id"].is_string(), "{fav}");

    // A tie goes to the more recent print.
    record_print(
        &app,
        &spool,
        "Tag%202",
        &[(red, "5")],
        "success",
        Some(600),
        None,
    )
    .await;
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["records"]["shortest_print"]["name"], "Tag 2");
    assert_eq!(usage["records"]["least_filament"]["name"], "Tag 2");

    // A print that took no time has no time to record: not the shortest.
    record_print(
        &app,
        &spool,
        "Zero",
        &[(red, "50")],
        "success",
        Some(0),
        None,
    )
    .await;
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["records"]["shortest_print"]["name"], "Tag 2");
}

#[tokio::test]
async fn an_exact_tie_for_favorite_filament_always_goes_the_same_way() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    with_power(&app).await;
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PLA (Rollcall)").await;
    let blue = priced_spool(&app, "Blue", "#0000ff", json!(20), "Blue PLA (Rollcall)").await;
    // One print, the same grams of each.
    let print = record_print(
        &app,
        red["id"].as_str().unwrap(),
        "Two%20tone",
        &[("Red PLA (Rollcall)", "10"), ("Blue PLA (Rollcall)", "10")],
        "success",
        Some(600),
        None,
    )
    .await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
    let used: Vec<&str> = p["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["filament_id"].as_str().unwrap())
        .collect();
    assert!(used.contains(&blue["filament_id"].as_str().unwrap()), "{p}");
    // The lower filament id wins, every time.
    let winner = [
        red["filament_id"].as_str().unwrap(),
        blue["filament_id"].as_str().unwrap(),
    ]
    .into_iter()
    .min()
    .unwrap();
    for _ in 0..12 {
        let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
        let fav = &usage["records"]["favorite_filament"];
        assert_eq!(fav["filament_id"], winner, "{fav}");
        assert_eq!(fav["grams"], 10.0);
    }
}

#[tokio::test]
async fn records_are_empty_when_every_print_failed() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    with_power(&app).await;
    let spool = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PLA (Rollcall)").await;
    let spool = spool["id"].as_str().unwrap().to_string();
    record_print(
        &app,
        &spool,
        "Oops",
        &[("Red PLA (Rollcall)", "50")],
        "failed",
        Some(900),
        None,
    )
    .await;
    let (status, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(status, StatusCode::OK);
    let records = usage["records"].as_object().expect("records");
    assert_eq!(records.len(), 6);
    assert!(records.values().all(Value::is_null), "{records:?}");
}

#[tokio::test]
async fn printers_show_their_electricity() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let x1c = with_power(&app).await;
    let spool = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PLA (Rollcall)").await;
    let spool = spool["id"].as_str().unwrap().to_string();
    let red = "Red PLA (Rollcall)";
    // Prints from the slicer have no printer of their own: put each on one.
    let put_on = |print: String, printer: String| {
        let pool = pool.clone();
        async move {
            pool.run(
                rollcall::db::q("UPDATE prints SET printer_id = $1 WHERE id = $2")
                    .bind(uuid::Uuid::parse_str(&printer).unwrap())
                    .bind(uuid::Uuid::parse_str(&print).unwrap()),
            )
            .await
            .unwrap();
        }
    };

    // Two prints on the X1C, a failed one too: both used electricity.
    let ok = record_print(
        &app,
        &spool,
        "Ok",
        &[(red, "10")],
        "success",
        Some(3600),
        None,
    )
    .await;
    let bad = record_print(
        &app,
        &spool,
        "Bad",
        &[(red, "10")],
        "failed",
        Some(1800),
        None,
    )
    .await;
    put_on(ok.clone(), x1c.clone()).await;
    put_on(bad.clone(), x1c.clone()).await;

    // A print left without a printer, logged while the X1C is the default:
    // it is priced at the X1C's watts and shows on "Slicer or by hand".
    let loose = record_print(
        &app,
        &spool,
        "Loose",
        &[(red, "10")],
        "success",
        Some(7200),
        None,
    )
    .await;

    // A printer without watts, now the default: its print has no electricity.
    let (status, mk4) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "MK4", "is_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mk4}");
    let mk4 = mk4["id"].as_str().unwrap().to_string();
    let cold = record_print(
        &app,
        &spool,
        "Cold",
        &[(red, "10")],
        "success",
        Some(3600),
        None,
    )
    .await;
    put_on(cold, mk4.clone()).await;

    let mut wh = 0.0;
    for id in [&ok, &bad] {
        let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
        wh += p["power_wh"].as_f64().expect("power_wh");
    }
    let expected = (wh / 1000.0 * 100.0).round() / 100.0;
    assert_eq!(expected, 0.3);

    let (status, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    let row = |id: &str| {
        usage["by_printer"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == id)
            .unwrap_or_else(|| panic!("no row for {id}: {usage}"))
            .clone()
    };
    let x = row(&x1c);
    assert_eq!(x["power_kwh"], expected, "{x}");
    assert_eq!(x["power_cost"], 0.09, "{x}");
    assert_eq!(x["power_currency"], "USD", "{x}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{loose}"), None).await;
    let loose_kwh = (p["power_wh"].as_f64().expect("power_wh") / 1000.0 * 100.0).round() / 100.0;
    assert!(loose_kwh > 0.0, "{p}");
    let none = usage["by_printer"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"].is_null())
        .unwrap_or_else(|| panic!("no row without a printer: {usage}"));
    assert_eq!(none["power_kwh"], loose_kwh, "{none}");
    let m = row(&mk4);
    for key in ["power_kwh", "power_cost", "power_currency"] {
        assert_eq!(m[key], Value::Null, "{key}: {m}");
    }
    // Only printers have electricity.
    for group in ["by_material", "by_brand", "top_projects"] {
        for g in usage[group].as_array().unwrap() {
            for key in ["power_kwh", "power_cost", "power_currency"] {
                assert_eq!(g[key], Value::Null, "{group} {key}: {g}");
            }
        }
    }
}

/// A printer's electricity priced in two currencies shows the account's
/// currency when it has one, else the larger; and a print before the range
/// counts toward neither the printer's electricity nor the records.
#[tokio::test]
async fn printer_electricity_mixes_currencies_and_keeps_to_the_range() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let x1c = with_power(&app).await;
    let spool = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PLA (Rollcall)").await;
    let spool = spool["id"].as_str().unwrap().to_string();
    let red = "Red PLA (Rollcall)";
    let run = |sql: &'static str, id: String| {
        let pool = pool.clone();
        async move {
            pool.run(rollcall::db::q(sql).bind(uuid::Uuid::parse_str(&id).unwrap()))
                .await
                .unwrap();
        }
    };

    let usd = record_print(
        &app,
        &spool,
        "Usd",
        &[(red, "10")],
        "success",
        Some(3600),
        None,
    )
    .await;
    let eur = record_print(
        &app,
        &spool,
        "Eur",
        &[(red, "10")],
        "success",
        Some(1800),
        None,
    )
    .await;
    let old = record_print(
        &app,
        &spool,
        "Old",
        &[(red, "90")],
        "success",
        Some(36000),
        None,
    )
    .await;
    // Slicer prints have no printer of their own; the X1C prices them all.
    for id in [&usd, &eur, &old] {
        pool.run(
            rollcall::db::q("UPDATE prints SET printer_id = $1 WHERE id = $2")
                .bind(uuid::Uuid::parse_str(&x1c).unwrap())
                .bind(uuid::Uuid::parse_str(id).unwrap()),
        )
        .await
        .unwrap();
    }
    // The second print was priced in euros, at more than the first.
    run(
        "UPDATE prints SET power_currency = 'EUR', power_cost = 5 WHERE id = $1",
        eur.clone(),
    )
    .await;
    // The long, heavy one was three years ago.
    pool.run(
        rollcall::db::q("UPDATE prints SET created_at = $1, finished_at = $1 WHERE id = $2")
            .bind(chrono::Utc::now() - chrono::Duration::days(3 * 365))
            .bind(uuid::Uuid::parse_str(&old).unwrap()),
    )
    .await
    .unwrap();

    let mut wh = 0.0;
    let mut usd_cost = 0.0;
    for id in [&usd, &eur] {
        let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
        wh += p["power_wh"].as_f64().expect("power_wh");
        if id == &usd {
            usd_cost = p["power_cost"].as_f64().expect("power_cost");
        }
    }
    let kwh = (wh / 1000.0 * 100.0).round() / 100.0;

    let x1c_row = |usage: &Value| {
        usage["by_printer"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == x1c.as_str())
            .unwrap_or_else(|| panic!("no X1C row: {usage}"))
            .clone()
    };

    // The account's currency is USD: that part shows, though EUR is larger.
    let (status, usage) = call(&app, Method::GET, "/stats/usage?months=12", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    let x = x1c_row(&usage);
    assert_eq!(x["power_kwh"], kwh, "the old print stayed in: {x}");
    assert_eq!(x["power_currency"], "USD", "{x}");
    assert_eq!(x["power_cost"], (usd_cost * 100.0).round() / 100.0, "{x}");
    // Nor does the old print hold a record.
    let r = &usage["records"];
    assert_eq!(r["longest_print"]["id"], usd.as_str(), "{r}");
    assert_eq!(r["shortest_print"]["id"], eur.as_str(), "{r}");
    for key in ["most_filament", "least_filament"] {
        assert_ne!(r[key]["id"], old.as_str(), "{key}: {r}");
    }

    // An account in a third currency gets the largest part: EUR.
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings["default_currency"] = json!("GBP");
    let (status, _) = call(&app, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, usage) = call(&app, Method::GET, "/stats/usage?months=12", None).await;
    let x = x1c_row(&usage);
    assert_eq!(x["power_currency"], "EUR", "{x}");
    assert_eq!(x["power_cost"], 5.0, "{x}");
}

/// `no_price` lists the spools the Value tile counts as without a price:
/// yours in stock with no purchase price.
#[tokio::test]
async fn spools_without_a_price_are_listed() {
    let pool = test_db().await;
    let app = app(pool).await;
    for (color, price, status) in [
        ("Priced", Some(20.0), "sealed"),
        ("Unpriced", None, "sealed"),
        ("Unpriced open", None, "active"),
        ("Used up", None, "empty"),
    ] {
        let mut body = new_spool(color, "#336699", 1000.0);
        body["purchase_price"] = json!(price);
        body["status"] = json!(status);
        let (code, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
    }
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["unpriced_spools"], 2, "{stats}");
    let (code, list) = call(&app, Method::GET, "/spools?no_price=true", None).await;
    assert_eq!(code, StatusCode::OK, "{list}");
    let mut colors: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["color_name"].as_str().unwrap())
        .collect();
    colors.sort();
    assert_eq!(colors, ["Unpriced", "Unpriced open"]);
}

/// Weighs a spool: the scale reads `gross` g with the spool on it.
async fn weigh(app: &Router, spool: &str, gross: f64) {
    let (status, body) = call(
        app,
        Method::POST,
        &format!("/spools/{spool}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": gross })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Logs a print by hand that took `grams` from a spool, on `printer` when
/// one is given. Returns the print's id.
async fn print_on(
    pool: &Db,
    app: &Router,
    spool: &str,
    grams: f64,
    printer: Option<&str>,
) -> String {
    let (status, print) = call(
        app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "filaments": [{ "spool_id": spool, "grams": grams }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();
    if let Some(printer) = printer {
        pool.run(
            rollcall::db::q("UPDATE prints SET printer_id = $1 WHERE id = $2")
                .bind(uuid::Uuid::parse_str(printer).unwrap())
                .bind(uuid::Uuid::parse_str(&id).unwrap()),
        )
        .await
        .unwrap();
    }
    id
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

/// A spool of 900 g on a 250 g empty spool. Returns its id.
async fn accuracy_spool(app: &Router, color: &str) -> String {
    let (status, s) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool(color, "#112233", 900.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

async fn accuracy(app: &Router) -> Value {
    let (status, body) = call(app, Method::GET, "/stats/slicer-accuracy", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// Two weigh-ins with only prints between them: what the slicer said
/// against what the scale saw. Other accounts see none of it.
#[tokio::test]
async fn slicer_accuracy_compares_a_clean_pair() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let x1c = new_printer(&alice, "X1C").await;
    let spool = accuracy_spool(&alice, "Black").await;

    let empty = accuracy(&alice).await;
    assert_eq!(empty["rows"], json!([]), "{empty}");
    assert_eq!(empty["total"]["pairs"], 0);
    assert_eq!(empty["total"]["percent"], Value::Null);

    // The first weigh-in has nothing before it.
    weigh(&alice, &spool, 1150.0).await;
    print_on(&pool, &alice, &spool, 60.0, Some(&x1c)).await;
    print_on(&pool, &alice, &spool, 40.0, Some(&x1c)).await;
    assert_eq!(accuracy(&alice).await["rows"], json!([]));
    // 900 g before, 790 g after: the scale saw 110 g, the slicer said 100 g.
    weigh(&alice, &spool, 1040.0).await;
    // Weighed again with no print between: nothing to compare.
    weigh(&alice, &spool, 1040.0).await;

    let report = accuracy(&alice).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{report}");
    let row = &rows[0];
    assert_eq!(row["name"], "Bambu Lab PETG HF · Black");
    assert_eq!(row["color_hex"], "#112233");
    assert_eq!(row["printer_id"], json!(x1c));
    assert_eq!(row["printer_name"], "X1C");
    assert_eq!(row["pairs"], 1);
    assert_eq!(row["weigh_ins"], 2);
    assert_eq!(row["slicer_g"], 100.0);
    assert_eq!(row["scale_g"], 110.0);
    assert_eq!(row["percent"], 10.0);
    assert_eq!(report["total"]["pairs"], 1);
    assert_eq!(report["total"]["slicer_g"], 100.0);
    assert_eq!(report["total"]["scale_g"], 110.0);
    assert_eq!(report["total"]["percent"], 10.0);

    // Bob sees none of it, and his own pair isn't in Alice's.
    let bobs = accuracy(&bob).await;
    assert_eq!(bobs["rows"], json!([]), "{bobs}");
    let his = accuracy_spool(&bob, "Red").await;
    weigh(&bob, &his, 1150.0).await;
    print_on(&pool, &bob, &his, 50.0, None).await;
    weigh(&bob, &his, 1100.0).await;
    assert_eq!(accuracy(&bob).await["rows"].as_array().unwrap().len(), 1);
    assert_eq!(accuracy(&alice).await["rows"].as_array().unwrap().len(), 1);

    // A spool of Bob's in a place shared with Alice is still only his.
    let (status, shelf) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shared rack", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{shelf}");
    let shelf = shelf["id"].as_str().unwrap();
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/spools/{his}/move"),
        Some(json!({ "location_id": shelf })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/locations/{shelf}/shares"),
        Some(json!({ "username": "alice", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&alice, Method::GET, &format!("/spools/{his}"), None).await;
    assert_eq!(status, StatusCode::OK, "shared with Alice");
    assert_eq!(accuracy(&alice).await["rows"].as_array().unwrap().len(), 1);
}

/// A pair with anything but prints between its weigh-ins (a quick deduct,
/// an undone print, a correction) says nothing about the slicer, and nor
/// does one the slicer put under 20 g. A spool used up or archived since
/// still counts.
#[tokio::test]
async fn slicer_accuracy_skips_broken_and_small_pairs() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = new_printer(&app, "X1C").await;
    let spool = accuracy_spool(&app, "Black").await;
    put_in_printer(&app, &printer, 0, &spool).await;

    // A quick deduct between.
    weigh(&app, &spool, 1150.0).await;
    print_on(&pool, &app, &spool, 100.0, Some(&printer)).await;
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/spools/{spool}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    weigh(&app, &spool, 1040.0).await;
    // A print undone between: the grams went back as a correction.
    let undone = print_on(&pool, &app, &spool, 100.0, Some(&printer)).await;
    print_on(&pool, &app, &spool, 50.0, Some(&printer)).await;
    let (status, body) = call(&app, Method::DELETE, &format!("/prints/{undone}"), None).await;
    assert!(status.is_success(), "{status} {body}");
    weigh(&app, &spool, 990.0).await;
    // Under 20 g from the slicer.
    print_on(&pool, &app, &spool, 19.0, Some(&printer)).await;
    weigh(&app, &spool, 970.0).await;
    assert_eq!(accuracy(&app).await["rows"], json!([]));

    // A clean pair on a spool archived since still counts.
    print_on(&pool, &app, &spool, 20.0, Some(&printer)).await;
    weigh(&app, &spool, 949.0).await;
    pool.run(
        rollcall::db::q("UPDATE spools SET status = 'archived' WHERE id = $1")
            .bind(uuid::Uuid::parse_str(&spool).unwrap()),
    )
    .await
    .unwrap();
    let report = accuracy(&app).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{report}");
    assert_eq!(rows[0]["pairs"], 1);
    assert_eq!(rows[0]["slicer_g"], 20.0);
    assert_eq!(rows[0]["scale_g"], 21.0);
    assert_eq!(rows[0]["percent"], 5.0);
}

/// Pairs are grouped by filament and printer; a pair whose prints came
/// from more than one printer, or from none, has no printer. Each group's
/// difference is weighted by grams, not an average of its pairs.
#[tokio::test]
async fn slicer_accuracy_groups_by_printer_and_weights_by_grams() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let x1c = new_printer(&app, "X1C").await;
    let p1s = new_printer(&app, "P1S").await;
    let black = accuracy_spool(&app, "Black").await;
    let white = accuracy_spool(&app, "White").await;

    // Black on the X1C: 100 g said, 110 g seen (+10%), then 300 g said and
    // seen (0%). By grams that is 410 / 400, +2.5%, not +5%.
    weigh(&app, &black, 1150.0).await;
    print_on(&pool, &app, &black, 100.0, Some(&x1c)).await;
    weigh(&app, &black, 1040.0).await;
    print_on(&pool, &app, &black, 300.0, Some(&x1c)).await;
    weigh(&app, &black, 740.0).await;
    // White on both printers: no printer. 100 g said, 80 g seen (-20%).
    weigh(&app, &white, 1150.0).await;
    print_on(&pool, &app, &white, 50.0, Some(&x1c)).await;
    print_on(&pool, &app, &white, 50.0, Some(&p1s)).await;
    weigh(&app, &white, 1070.0).await;
    // Then a print with no printer: no printer either, in the same row.
    print_on(&pool, &app, &white, 100.0, None).await;
    weigh(&app, &white, 970.0).await;

    let report = accuracy(&app).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{report}");
    // The largest difference first.
    assert_eq!(rows[0]["name"], "Bambu Lab PETG HF · White");
    assert_eq!(rows[0]["printer_id"], Value::Null);
    assert_eq!(rows[0]["printer_name"], Value::Null);
    assert_eq!(rows[0]["pairs"], 2);
    assert_eq!(rows[0]["weigh_ins"], 3);
    assert_eq!(rows[0]["slicer_g"], 200.0);
    assert_eq!(rows[0]["scale_g"], 180.0);
    assert_eq!(rows[0]["percent"], -10.0);
    assert_eq!(rows[1]["name"], "Bambu Lab PETG HF · Black");
    assert_eq!(rows[1]["printer_name"], "X1C");
    assert_eq!(rows[1]["pairs"], 2);
    assert_eq!(rows[1]["weigh_ins"], 3);
    assert_eq!(rows[1]["slicer_g"], 400.0);
    assert_eq!(rows[1]["scale_g"], 410.0);
    assert_eq!(rows[1]["percent"], 2.5);
    // Over everything: 590 / 600.
    let total = &report["total"];
    assert_eq!(total["pairs"], 4);
    assert_eq!(total["weigh_ins"], 6);
    assert_eq!(total["slicer_g"], 600.0);
    assert_eq!(total["scale_g"], 590.0);
    assert_eq!(total["percent"], -1.7);
}

/// Like the rest of the page, only weigh-ins in the months asked for count.
#[tokio::test]
async fn slicer_accuracy_follows_the_months() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let spool = accuracy_spool(&app, "Black").await;
    weigh(&app, &spool, 1150.0).await;
    print_on(&pool, &app, &spool, 100.0, None).await;
    weigh(&app, &spool, 1040.0).await;
    let old = chrono::Utc::now() - chrono::Duration::days(400);
    pool.run(rollcall::db::q("UPDATE spool_weight_events SET created_at = $1").bind(old))
        .await
        .unwrap();
    // The second weigh-in decides: one opened long ago and closed now counts.
    let other = accuracy_spool(&app, "White").await;
    weigh(&app, &other, 1150.0).await;
    print_on(&pool, &app, &other, 100.0, None).await;
    pool.run(
        rollcall::db::q("UPDATE spool_weight_events SET created_at = $1 WHERE spool_id = $2")
            .bind(old)
            .bind(uuid::Uuid::parse_str(&other).unwrap()),
    )
    .await
    .unwrap();
    weigh(&app, &other, 1040.0).await;
    for (months, pairs) in [(12, 1), (24, 2)] {
        let (status, body) = call(
            &app,
            Method::GET,
            &format!("/stats/slicer-accuracy?months={months}&tz=-300"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["total"]["pairs"], pairs, "{months} months: {body}");
    }
    let (status, _) = call(&app, Method::GET, "/stats/slicer-accuracy?tz=9999", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Gives a spool's weight log one line a minute, in the order it was
/// written, from an hour ago. Returns each line's time.
async fn restamp(pool: &Db, spool: &str) -> Vec<chrono::DateTime<chrono::Utc>> {
    let spool = uuid::Uuid::parse_str(spool).unwrap();
    let ids: Vec<i64> = pool
        .column(
            rollcall::db::q("SELECT id FROM spool_weight_events WHERE spool_id = $1 ORDER BY id")
                .bind(spool),
        )
        .await
        .unwrap();
    let base = chrono::Utc::now() - chrono::Duration::hours(1);
    let mut times = Vec::new();
    for (i, id) in ids.into_iter().enumerate() {
        let at = base + chrono::Duration::minutes(i as i64);
        pool.run(
            rollcall::db::q("UPDATE spool_weight_events SET created_at = $1 WHERE id = $2")
                .bind(at)
                .bind(id),
        )
        .await
        .unwrap();
        times.push(at);
    }
    times
}

/// A scale that reports while the spool prints logs weigh-ins during the
/// print. Those don't open or close a pair: it runs from the last
/// weigh-in before the print started to the first after it finished.
#[tokio::test]
async fn slicer_accuracy_ignores_weigh_ins_during_a_print() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = new_printer(&app, "X1C").await;
    let spool = accuracy_spool(&app, "Black").await;
    // 900 g before; the scale follows the print down to 801 g.
    weigh(&app, &spool, 1150.0).await;
    for gross in [1120.0, 1090.0, 1051.0] {
        weigh(&app, &spool, gross).await;
    }
    let print = print_on(&pool, &app, &spool, 100.0, Some(&printer)).await;
    // 800 g after.
    weigh(&app, &spool, 1050.0).await;
    let times = restamp(&pool, &spool).await;
    // Line 0 is the spool's start; 1 the weigh-in before; 2-4 during; 5
    // the print, logged as it finished; 6 the weigh-in after.
    pool.run(
        rollcall::db::q("UPDATE prints SET started_at = $1, finished_at = $2 WHERE id = $3")
            .bind(times[1] + chrono::Duration::seconds(30))
            .bind(times[5])
            .bind(uuid::Uuid::parse_str(&print).unwrap()),
    )
    .await
    .unwrap();
    let report = accuracy(&app).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{report}");
    assert_eq!(rows[0]["slicer_g"], 100.0);
    assert_eq!(rows[0]["scale_g"], 100.0);
    assert_eq!(rows[0]["percent"], 0.0);
    assert_eq!(rows[0]["weigh_ins"], 2);
    assert_eq!(report["skipped"], 0);
}

/// A print undone or deleted after the pair closed takes the pair with it:
/// its line stays in the log, but no print points at it any more.
#[tokio::test]
async fn slicer_accuracy_drops_a_print_undone_later() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = new_printer(&app, "X1C").await;
    for undo in [false, true] {
        let spool = accuracy_spool(&app, if undo { "White" } else { "Black" }).await;
        weigh(&app, &spool, 1150.0).await;
        let print = print_on(&pool, &app, &spool, 100.0, Some(&printer)).await;
        weigh(&app, &spool, 1040.0).await;
        let (status, body) = if undo {
            call(
                &app,
                Method::POST,
                &format!("/prints/{print}/slots/1/undo"),
                None,
            )
            .await
        } else {
            call(&app, Method::DELETE, &format!("/prints/{print}"), None).await
        };
        assert!(status.is_success(), "{status} {body}");
    }
    let report = accuracy(&app).await;
    assert_eq!(report["rows"], json!([]), "{report}");
    assert_eq!(report["total"]["pairs"], 0);
}

/// Readings that can't be right are left out and counted: a spool heavier
/// after printing, a drop far from what the slicer said, a tare changed
/// between, a reading at or under the empty spool. A weigh-in right after
/// another replaces it, so weighing again fixes a wrong reading.
#[tokio::test]
async fn slicer_accuracy_skips_readings_that_cant_be_right() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let id = |s: &str| uuid::Uuid::parse_str(s).unwrap();

    // Heavier after a 100 g print.
    let heavier = accuracy_spool(&app, "Heavier").await;
    weigh(&app, &heavier, 1150.0).await;
    print_on(&pool, &app, &heavier, 100.0, None).await;
    weigh(&app, &heavier, 1160.0).await;
    // 2.5 times what the slicer said.
    let far = accuracy_spool(&app, "Far").await;
    weigh(&app, &far, 1150.0).await;
    print_on(&pool, &app, &far, 100.0, None).await;
    weigh(&app, &far, 900.0).await;
    // The tare changed from 250 g to 200 g between, with no line in the log.
    let tare = accuracy_spool(&app, "Tare").await;
    weigh(&app, &tare, 1150.0).await;
    print_on(&pool, &app, &tare, 100.0, None).await;
    pool.run(
        rollcall::db::q("UPDATE spools SET tare_weight_g = 200 WHERE id = $1").bind(id(&tare)),
    )
    .await
    .unwrap();
    weigh(&app, &tare, 990.0).await;
    // 150 g left, 150 g printed, then a reading under the empty spool: it
    // shows 0 g, though the spool may have lost more.
    let under = accuracy_spool(&app, "Under").await;
    weigh(&app, &under, 400.0).await;
    print_on(&pool, &app, &under, 150.0, None).await;
    weigh(&app, &under, 240.0).await;
    let report = accuracy(&app).await;
    assert_eq!(report["rows"], json!([]), "{report}");
    assert_eq!(report["skipped"], 4);

    // A wrong reading, then the right one: the right one closes the pair.
    let fixed = accuracy_spool(&app, "Fixed").await;
    weigh(&app, &fixed, 1150.0).await;
    print_on(&pool, &app, &fixed, 100.0, None).await;
    weigh(&app, &fixed, 1300.0).await;
    weigh(&app, &fixed, 1040.0).await;
    // Two readings before the prints: the later one opens the pair.
    let opened = accuracy_spool(&app, "Opened").await;
    weigh(&app, &opened, 1200.0).await;
    weigh(&app, &opened, 1150.0).await;
    print_on(&pool, &app, &opened, 100.0, None).await;
    weigh(&app, &opened, 1040.0).await;

    let report = accuracy(&app).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{report}");
    for row in rows {
        assert_eq!(row["pairs"], 1, "{row}");
        assert_eq!(row["weigh_ins"], 2, "{row}");
        assert_eq!(row["slicer_g"], 100.0, "{row}");
        assert_eq!(row["scale_g"], 110.0, "{row}");
    }
    assert_eq!(report["skipped"], 4);
}

/// Changes a spool's weight some other way than a weigh-in or a print.
async fn change_weight(app: &Router, spool: &str, kind: &str, delta: f64) {
    let (status, body) = call(
        app,
        Method::POST,
        &format!("/spools/{spool}/weight"),
        Some(json!({ "kind": kind, "delta_g": delta })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A correction (a new remaining weight) or filament put back on the spool
/// between two weigh-ins breaks the pair, like a quick deduct does. The
/// weigh-in after it opens the next pair.
#[tokio::test]
async fn slicer_accuracy_skips_a_correction_or_a_refill_between() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let corrected = accuracy_spool(&app, "Corrected").await;
    weigh(&app, &corrected, 1150.0).await;
    print_on(&pool, &app, &corrected, 100.0, None).await;
    change_weight(&app, &corrected, "correction", -5.0).await;
    weigh(&app, &corrected, 1040.0).await;
    let refilled = accuracy_spool(&app, "Refilled").await;
    weigh(&app, &refilled, 700.0).await;
    print_on(&pool, &app, &refilled, 100.0, None).await;
    change_weight(&app, &refilled, "correction", 400.0).await;
    weigh(&app, &refilled, 1000.0).await;
    let report = accuracy(&app).await;
    assert_eq!(report["rows"], json!([]), "{report}");
    assert_eq!(
        report["skipped"], 0,
        "left out, not counted as bad readings"
    );

    // The weigh-in after the correction opens a clean pair.
    print_on(&pool, &app, &corrected, 100.0, None).await;
    weigh(&app, &corrected, 940.0).await;
    let report = accuracy(&app).await;
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{report}");
    assert_eq!(rows[0]["name"], "Bambu Lab PETG HF · Corrected");
    assert_eq!(rows[0]["slicer_g"], 100.0);
    assert_eq!(rows[0]["scale_g"], 100.0);
}

/// The scale may see from half to twice what the slicer said, both ends
/// included; outside that the pair is a bad reading.
#[tokio::test]
async fn slicer_accuracy_keeps_half_to_twice() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // 900 g before each 100 g print; the gross after says what the scale saw.
    for (color, after) in [
        ("Half", 1100.0),
        ("Under half", 1101.0),
        ("Twice", 950.0),
        ("Over twice", 949.0),
    ] {
        let spool = accuracy_spool(&app, color).await;
        weigh(&app, &spool, 1150.0).await;
        print_on(&pool, &app, &spool, 100.0, None).await;
        weigh(&app, &spool, after).await;
    }
    let report = accuracy(&app).await;
    assert_eq!(report["skipped"], 2, "{report}");
    let mut kept: Vec<(String, f64)> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_string(),
                r["scale_g"].as_f64().unwrap(),
            )
        })
        .collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        kept,
        [
            ("Bambu Lab PETG HF · Half".to_string(), 50.0),
            ("Bambu Lab PETG HF · Twice".to_string(), 200.0),
        ]
    );
}

/// Sets the times of a spool's weight log, in the order it was written.
async fn stamp(pool: &Db, spool: &str, times: &[chrono::DateTime<chrono::Utc>]) {
    let spool = uuid::Uuid::parse_str(spool).unwrap();
    let ids: Vec<i64> = pool
        .column(
            rollcall::db::q("SELECT id FROM spool_weight_events WHERE spool_id = $1 ORDER BY id")
                .bind(spool),
        )
        .await
        .unwrap();
    assert_eq!(ids.len(), times.len(), "one time per line");
    for (id, at) in ids.into_iter().zip(times) {
        pool.run(
            rollcall::db::q("UPDATE spool_weight_events SET created_at = $1 WHERE id = $2")
                .bind(*at)
                .bind(id),
        )
        .await
        .unwrap();
    }
}

async fn accuracy_over(app: &Router, months: u32) -> Value {
    let (status, body) = call(
        app,
        Method::GET,
        &format!("/stats/slicer-accuracy?months={months}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// A pair opened before the months asked for and closed in them counts
/// whole: every print since its first weigh-in, also those before the
/// range. A pair closed before the range doesn't count, and isn't a
/// skipped one either.
#[tokio::test]
async fn slicer_accuracy_reads_back_to_a_pairs_first_weigh_in() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let spool = accuracy_spool(&app, "Black").await;
    // 900 g; 50 g said, 50 g seen. Then 60 g and 40 g said, 110 g seen.
    weigh(&app, &spool, 1150.0).await;
    print_on(&pool, &app, &spool, 50.0, None).await;
    weigh(&app, &spool, 1100.0).await;
    print_on(&pool, &app, &spool, 60.0, None).await;
    print_on(&pool, &app, &spool, 40.0, None).await;
    weigh(&app, &spool, 990.0).await;
    let now = chrono::Utc::now();
    let old = now - chrono::Duration::days(400);
    let min = chrono::Duration::minutes;
    stamp(
        &pool,
        &spool,
        &[
            old - min(60),
            old - min(50),
            old - min(40),
            old - min(30),
            // The 60 g print before the range, the 40 g one in it.
            old - min(20),
            now - min(30),
            now - min(20),
        ],
    )
    .await;
    let report = accuracy_over(&app, 12).await;
    assert_eq!(report["total"]["pairs"], 1, "{report}");
    assert_eq!(report["total"]["slicer_g"], 100.0, "{report}");
    assert_eq!(report["total"]["scale_g"], 110.0, "{report}");
    assert_eq!(report["total"]["weigh_ins"], 2, "{report}");
    assert_eq!(report["skipped"], 0, "{report}");
    let report = accuracy_over(&app, 24).await;
    assert_eq!(report["total"]["pairs"], 2, "{report}");
    assert_eq!(report["total"]["slicer_g"], 150.0, "{report}");
}

/// The last weigh-in before the range was taken while a print ran, so it
/// opens nothing: the pair still runs from the weigh-in before that print.
#[tokio::test]
async fn slicer_accuracy_passes_over_a_weigh_in_during_a_print_across_the_range() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let spool = accuracy_spool(&app, "Black").await;
    // 900 g before; the scale follows a 100 g print down while a 20 g
    // print is logged on the same spool, and 780 g after both.
    weigh(&app, &spool, 1150.0).await;
    weigh(&app, &spool, 1120.0).await;
    weigh(&app, &spool, 1090.0).await;
    print_on(&pool, &app, &spool, 20.0, None).await;
    let long = print_on(&pool, &app, &spool, 100.0, None).await;
    weigh(&app, &spool, 1030.0).await;
    let now = chrono::Utc::now();
    let old = now - chrono::Duration::days(400);
    let min = chrono::Duration::minutes;
    stamp(
        &pool,
        &spool,
        &[
            old - min(60),
            old,
            old + min(2),
            old + min(3),
            old + min(4),
            now - min(30),
            now - min(20),
        ],
    )
    .await;
    // The 100 g print ran from just after the first weigh-in until it was
    // logged, in the range.
    pool.run(
        rollcall::db::q("UPDATE prints SET started_at = $1, finished_at = $2 WHERE id = $3")
            .bind(old + min(1))
            .bind(now - min(30))
            .bind(uuid::Uuid::parse_str(&long).unwrap()),
    )
    .await
    .unwrap();
    let report = accuracy_over(&app, 12).await;
    assert_eq!(report["total"]["pairs"], 1, "{report}");
    assert_eq!(report["total"]["slicer_g"], 120.0, "{report}");
    assert_eq!(report["total"]["scale_g"], 120.0, "{report}");
    assert_eq!(report["total"]["weigh_ins"], 2, "{report}");
}

/// A print logged before the range whose time says it ran on into it: a
/// weigh-in taken while it ran is passed over too.
#[tokio::test]
async fn slicer_accuracy_follows_a_print_running_on_into_the_range() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let spool = accuracy_spool(&app, "Black").await;
    weigh(&app, &spool, 1150.0).await;
    let running = print_on(&pool, &app, &spool, 50.0, None).await;
    weigh(&app, &spool, 1100.0).await;
    print_on(&pool, &app, &spool, 50.0, None).await;
    weigh(&app, &spool, 1050.0).await;
    let now = chrono::Utc::now();
    let old = now - chrono::Duration::days(400);
    let min = chrono::Duration::minutes;
    stamp(
        &pool,
        &spool,
        &[
            old - min(60),
            old,
            old + min(1),
            old + min(2),
            old + min(3),
            now - min(20),
        ],
    )
    .await;
    pool.run(
        rollcall::db::q("UPDATE prints SET started_at = $1, finished_at = $2 WHERE id = $3")
            .bind(old + chrono::Duration::seconds(30))
            .bind(now - min(30))
            .bind(uuid::Uuid::parse_str(&running).unwrap()),
    )
    .await
    .unwrap();
    let report = accuracy_over(&app, 12).await;
    assert_eq!(report["total"]["pairs"], 1, "{report}");
    assert_eq!(report["total"]["slicer_g"], 100.0, "{report}");
    assert_eq!(report["total"]["scale_g"], 100.0, "{report}");
}

/// The ids of a spool's weight log, in the order it was written.
async fn line_ids(pool: &Db, spool: &str) -> Vec<i64> {
    pool.column(
        rollcall::db::q("SELECT id FROM spool_weight_events WHERE spool_id = $1 ORDER BY id")
            .bind(uuid::Uuid::parse_str(spool).unwrap()),
    )
    .await
    .unwrap()
}

async fn set_print_times(
    pool: &Db,
    print: &str,
    started: chrono::DateTime<chrono::Utc>,
    finished: chrono::DateTime<chrono::Utc>,
) {
    pool.run(
        rollcall::db::q("UPDATE prints SET started_at = $1, finished_at = $2 WHERE id = $3")
            .bind(started)
            .bind(finished)
            .bind(uuid::Uuid::parse_str(print).unwrap()),
    )
    .await
    .unwrap();
}

/// Slicer accuracy reads each spool's log from a cut before the range, not
/// all of it, and gets what reading all of it gets: with a scale that
/// reported during a print before the range, a pair opened before the
/// range, two prints at once, a print running on into the range, and a
/// spool never weighed. Only a cut on a weigh-in another print ran over
/// has the spool read again whole, and those are read together.
#[tokio::test]
async fn slicer_accuracy_cut_reads_what_the_whole_log_says() {
    let pool = test_db().await;
    let (app, me) = as_user(&pool, "alice").await;
    let me = uuid::Uuid::parse_str(&me).unwrap();
    let now = chrono::Utc::now();
    let old = now - chrono::Duration::days(400);
    let min = chrono::Duration::minutes;

    // A scale that followed a 100 g print down, all before the range; a
    // 20 g print and the closing weigh-in in it.
    let scale = accuracy_spool(&app, "Scale").await;
    weigh(&app, &scale, 1150.0).await;
    weigh(&app, &scale, 1120.0).await;
    weigh(&app, &scale, 1090.0).await;
    let p = print_on(&pool, &app, &scale, 100.0, None).await;
    print_on(&pool, &app, &scale, 20.0, None).await;
    weigh(&app, &scale, 1030.0).await;
    stamp(
        &pool,
        &scale,
        &[
            old - min(60),
            old,
            old + min(2),
            old + min(3),
            old + min(5),
            now - min(30),
            now - min(20),
        ],
    )
    .await;
    set_print_times(&pool, &p, old + min(1), old + min(5)).await;

    // A pair closed before the range, and one opened before it.
    let opened = accuracy_spool(&app, "Opened").await;
    weigh(&app, &opened, 1150.0).await;
    print_on(&pool, &app, &opened, 50.0, None).await;
    weigh(&app, &opened, 1100.0).await;
    print_on(&pool, &app, &opened, 60.0, None).await;
    print_on(&pool, &app, &opened, 40.0, None).await;
    weigh(&app, &opened, 990.0).await;
    stamp(
        &pool,
        &opened,
        &[
            old - min(60),
            old - min(50),
            old - min(40),
            old - min(30),
            old - min(20),
            now - min(30),
            now - min(20),
        ],
    )
    .await;

    // Two prints at once: a short one logged while a long one ran on into
    // the range, with the scale reporting.
    let two = accuracy_spool(&app, "Two").await;
    weigh(&app, &two, 1150.0).await;
    weigh(&app, &two, 1120.0).await;
    print_on(&pool, &app, &two, 20.0, None).await;
    weigh(&app, &two, 1080.0).await;
    let long = print_on(&pool, &app, &two, 100.0, None).await;
    weigh(&app, &two, 1030.0).await;
    stamp(
        &pool,
        &two,
        &[
            old - min(60),
            old,
            old + min(2),
            old + min(3),
            old + min(4),
            now - min(30),
            now - min(20),
        ],
    )
    .await;
    set_print_times(&pool, &long, old + min(1), now - min(30)).await;

    // A print logged before the range whose times say it ran on into it.
    let running = accuracy_spool(&app, "Running").await;
    weigh(&app, &running, 1150.0).await;
    let r = print_on(&pool, &app, &running, 50.0, None).await;
    weigh(&app, &running, 1100.0).await;
    print_on(&pool, &app, &running, 50.0, None).await;
    weigh(&app, &running, 1050.0).await;
    stamp(
        &pool,
        &running,
        &[
            old - min(60),
            old,
            old + min(1),
            old + min(2),
            old + min(3),
            now - min(20),
        ],
    )
    .await;
    set_print_times(
        &pool,
        &r,
        old + chrono::Duration::seconds(30),
        now - min(30),
    )
    .await;

    // Weighed only before the range: its pair counts over 24 months, but
    // not over 12, where it isn't read at all.
    let before = accuracy_spool(&app, "Before").await;
    weigh(&app, &before, 1150.0).await;
    print_on(&pool, &app, &before, 50.0, None).await;
    weigh(&app, &before, 1100.0).await;
    stamp(
        &pool,
        &before,
        &[old - min(70), old - min(60), old - min(50), old - min(40)],
    )
    .await;

    // Never weighed.
    let never = accuracy_spool(&app, "Never").await;
    print_on(&pool, &app, &never, 30.0, None).await;
    print_on(&pool, &app, &never, 30.0, None).await;
    stamp(&pool, &never, &[old - min(60), old, now - min(30)]).await;

    let tz = rollcall::repo::stats::clock(0).unwrap();
    for months in [1, 12, 24, 120] {
        let cut = rollcall::repo::stats::slicer_accuracy(&pool, me, months, tz)
            .await
            .unwrap();
        let whole = rollcall::repo::stats::slicer_accuracy_uncut(&pool, me, months, tz)
            .await
            .unwrap();
        let (cut, whole) = (
            serde_json::to_value(cut).unwrap(),
            serde_json::to_value(whole).unwrap(),
        );
        assert_eq!(cut, whole, "{months} months");
    }
    let report = accuracy_over(&app, 12).await;
    assert_eq!(report["total"]["pairs"], 4, "{report}");

    // Each log from its cut: what was read, and what was read again.
    let (read, again) = rollcall::repo::stats::slicer_accuracy_read(&pool, me, 12, tz)
        .await
        .unwrap();
    let mut want: Vec<i64> = Vec::new();
    for (spool, from) in [
        // From the weigh-in before the print the scale followed.
        (&scale, 1),
        // From the weigh-in that closed the old pair.
        (&opened, 3),
        // From a weigh-in the long print ran over: read again.
        (&two, 2),
        // The print running on, for its window; then from the weigh-in
        // it ran over: read again.
        (&running, 2),
        // Never weighed, or weighed only before the range: no pair can
        // close in it, so neither is read at all.
    ] {
        want.extend(&line_ids(&pool, spool).await[from..]);
    }
    let mut read = read;
    read.sort();
    want.sort();
    assert_eq!(read, want);
    let mut again: Vec<String> = again.iter().map(|id| id.to_string()).collect();
    again.sort();
    let mut want = vec![two.clone(), running.clone()];
    want.sort();
    assert_eq!(again, want);
}
