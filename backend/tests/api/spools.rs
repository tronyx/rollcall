//! Spools: adding, weighing, finding, merging and changing them, custom fields and labels.

use super::*;

#[tokio::test]
async fn low_stock_goes_by_all_of_a_filament() {
    let pool = test_db().await;
    let app = app(pool).await;
    let low = |app: &Router| {
        let app = app.clone();
        async move {
            let (_, stats) = call(&app, Method::GET, "/stats", None).await;
            let (_, list) = call(&app, Method::GET, "/spools?low_stock=true", None).await;
            (
                stats["low_stock_count"].clone(),
                list.as_array().unwrap().len(),
            )
        }
    };

    let (_, first) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "000", 1000.0)),
    )
    .await;
    let id = first["id"].as_str().unwrap().to_string();
    // 400 g gross less 250 g tare: 150 g, under the 200 g default.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 400 })),
    )
    .await;
    assert_eq!(change["spool"]["is_low_stock"], true);
    assert_eq!(low(&app).await, (json!(1), 1));

    // Another spool of the same filament: the first one isn't low any more.
    let (_, second) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "000", 1000.0)),
    )
    .await;
    assert_eq!(second["filament_id"], first["filament_id"]);
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(spool["is_low_stock"], false);
    assert_eq!(low(&app).await, (json!(0), 0));

    // A spool of another filament doesn't count.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "fff", 1000.0)),
    )
    .await;
    let second_id = second["id"].as_str().unwrap();
    // Once the other Black spool is used up, the first is low again.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{second_id}/weight"),
        Some(
            json!({ "kind": "print", "delta_g": -1000, "print_name": "Big", "allow_empty": true }),
        ),
    )
    .await;
    assert_eq!(change["spool"]["status"], "empty");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(spool["is_low_stock"], true);
    assert_eq!(low(&app).await, (json!(1), 1));
}

#[tokio::test]
async fn spool_lifecycle() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "000", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let id = spool["id"].as_str().unwrap().to_string();
    assert_eq!(
        spool["brand_name"], "Bambu Lab",
        "known brands are canonicalized"
    );
    assert_eq!(spool["material_code"], "PETG");
    assert_eq!(spool["color_hex"], "#000000");
    assert_eq!(spool["status"], "sealed");
    assert_eq!(spool["currency"], "USD");

    // Same product again reuses the filament row.
    let (_, second) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("black", "#000000", 400.0)),
    )
    .await;
    assert_eq!(second["filament_id"], spool["filament_id"]);

    // Quick adjust opens the spool.
    let (status, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -50 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert_eq!(change["spool"]["remaining_weight_g"], 950.0);
    assert_eq!(change["spool"]["status"], "active");
    assert_eq!(change["event"]["delta_g"], -50.0);

    // Weigh-in subtracts tare: 400 g gross - 250 g tare = 150 g → low stock.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 400 })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 150.0);
    // Not low: the other spool of the same filament holds 400 g more.
    assert_eq!(change["spool"]["is_low_stock"], false);

    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["low_stock_count"], 0);
    assert_eq!(stats["remaining_kg"], 0.55);

    // Logging a print larger than what's left empties the spool.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "print", "delta_g": -500, "print_name": "Benchy" })),
    )
    .await;
    assert_eq!(change["spool"]["status"], "empty");
    assert_eq!(change["spool"]["remaining_weight_g"], 0.0);
    assert!(change["spool"]["emptied_at"].is_string());

    // Empty spools are hidden by default.
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    let kinds: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["print", "weigh_in", "quick_adjust", "initial"]);

    // Coming out of the dryer sets when it was last dried.
    let other = second["id"].as_str().unwrap().to_string();
    let put = |status: &'static str, dried: Value| {
        let (app, uri) = (app.clone(), format!("/spools/{other}"));
        let body = json!({
            "filament_id": second["filament_id"], "status": status, "initial_weight_g": 1000,
            "currency": "USD", "last_dried_at": dried
        });
        async move { call(&app, Method::PUT, &uri, Some(body)).await.1 }
    };
    let time = |v: &Value| {
        let text = v["last_dried_at"].as_str().unwrap_or_else(|| panic!("{v}"));
        chrono::DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    };
    let started = chrono::Utc::now() - chrono::Duration::seconds(1);
    let drying = put("drying", Value::Null).await;
    assert_eq!(drying["status"], "drying");
    assert!(drying["last_dried_at"].is_null(), "{drying}");
    let dried = put("active", Value::Null).await;
    assert_eq!(dried["status"], "active");
    assert!(time(&dried) >= started, "{dried}");

    // A time given with the change is kept as given.
    put("drying", dried["last_dried_at"].clone()).await;
    let given = put("active", json!("2026-01-02T03:04:00Z")).await;
    assert_eq!(time(&given).to_rfc3339(), "2026-01-02T03:04:00+00:00");

    // Changing several at once does the same.
    for status in ["drying", "active"] {
        let (code, done) = call(
            &app,
            Method::POST,
            "/spools/batch",
            Some(json!({ "ids": [other], "action": "status", "status": status })),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{done}");
        assert_eq!(done["changed"], 1, "{done}");
    }
    let (_, batched) = call(&app, Method::GET, &format!("/spools/{other}"), None).await;
    assert!(time(&batched) >= started, "{batched}");

    // A time set while it was drying is the one that stays.
    put("drying", batched["last_dried_at"].clone()).await;
    let later = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let set = put("drying", json!(later)).await;
    let out = put("active", set["last_dried_at"].clone()).await;
    assert_eq!(time(&out), time(&set));
    assert!(time(&out) > chrono::Utc::now(), "{out}");

    // Marking it empty takes what was left off, as a correction.
    let empty = put("empty", out["last_dried_at"].clone()).await;
    assert_eq!(empty["status"], "empty", "{empty}");
    assert_eq!(empty["remaining_weight_g"].as_f64(), Some(0.0), "{empty}");
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{other}/weight-events"),
        None,
    )
    .await;
    let last = &history.as_array().unwrap_or_else(|| panic!("{history}"))[0];
    assert_eq!(last["kind"], "correction", "{history}");
    assert_eq!(last["delta_g"].as_f64(), Some(-400.0), "{history}");
    assert_eq!(last["note"], "Marked empty", "{history}");
}

#[tokio::test]
async fn several_spools_in_one_entry() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Two 1 kg spools: one entry, 2 kg between them.
    let mut body = new_spool("Red", "c00", 0.0);
    body.as_object_mut().unwrap().remove("remaining_weight_g");
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    let (status, s) = call(&app, Method::POST, "/spools", Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    assert_eq!(s["spool_count"], 2);
    assert_eq!(s["spools_left"], 2);
    assert_eq!(s["initial_weight_g"], 2000.0);
    assert_eq!(s["spool_weight_g"], 1000.0);
    assert_eq!(s["remaining_weight_g"], 2000.0);
    assert_eq!(s["remaining_pct"], 100.0);
    let id = s["id"].as_str().unwrap().to_string();
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Using 300 g starts the first spool.
    let (_, c) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -300 })),
    )
    .await;
    assert_eq!(c["spool"]["remaining_weight_g"], 1700.0);
    assert_eq!(c["spool"]["spools_left"], 2);
    assert_eq!(c["spool"]["remaining_pct"], 85.0);
    // The dashboard counts both: the open one and the sealed one.
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2, "{stats}");
    assert_eq!(stats["spools_active"], 1);
    assert_eq!(stats["spools_sealed"], 1);

    // Weighing the spool in use (250 g empty) keeps the full one counted.
    let (_, c) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 850 })),
    )
    .await;
    assert_eq!(c["spool"]["remaining_weight_g"], 1600.0, "{c}");

    // Buying another adds a full spool, logged in the history.
    let edit = json!({
        "filament_id": s["filament_id"], "status": "active", "initial_weight_g": 3000,
        "tare_weight_g": 250, "currency": "USD", "spool_count": 3
    });
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}"),
        Some(edit.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 3);
    assert_eq!(e["remaining_weight_g"], 2600.0);
    assert_eq!(e["spools_left"], 3);
    assert_eq!(e["remaining_pct"], 86.7);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "correction");
    assert_eq!(history[0]["delta_g"], 1000.0);

    // Back down to one spool takes two full ones off.
    let mut one = edit.clone();
    one["initial_weight_g"] = json!(1000);
    one["spool_count"] = json!(1);
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}"),
        Some(one.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 1);
    assert_eq!(e["remaining_weight_g"], 600.0);

    // A second spool added by mistake, then taken off again.
    let mut full = new_spool("Blue", "00c", 0.0);
    full.as_object_mut().unwrap().remove("remaining_weight_g");
    full["initial_weight_g"] = json!(1000);
    let (_, f) = call(&app, Method::POST, "/spools", Some(full)).await;
    let fid = f["id"].as_str().unwrap().to_string();
    let mut two = json!({
        "filament_id": f["filament_id"], "status": "sealed", "initial_weight_g": 2000,
        "tare_weight_g": 250, "currency": "USD", "spool_count": 2
    });
    let (_, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{fid}"),
        Some(two.clone()),
    )
    .await;
    assert_eq!(e["remaining_weight_g"], 2000.0, "{e}");
    two["initial_weight_g"] = json!(1000);
    two["spool_count"] = json!(1);
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{fid}"),
        Some(two.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 1);
    assert_eq!(e["remaining_weight_g"], 1000.0);
    assert_eq!(e["status"], "sealed");

    // A smaller net weight cuts what's left down to it.
    two["initial_weight_g"] = json!(750);
    let (status, e) = call(&app, Method::PUT, &format!("/spools/{fid}"), Some(two)).await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["remaining_weight_g"], 750.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{fid}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["note"], "Cut down to the new net weight");
    assert_eq!(history[1]["note"], "Spools: 2 → 1");

    for n in [0, 1000] {
        body["spool_count"] = json!(n);
        let (status, _) = call(&app, Method::POST, "/spools", Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "spool_count {n}");
    }
}

#[tokio::test]
async fn finds_and_merges_duplicates() {
    let pool = test_db().await;
    let app = app(pool).await;

    let mut one = new_spool("Red", "c00", 1000.0);
    one["label_code"] = json!("R-1");
    one["purchase_price"] = json!(20);
    let (_, a) = call(&app, Method::POST, "/spools", Some(one)).await;
    let a_id = a["id"].as_str().unwrap().to_string();
    let mut two = new_spool("Red", "c00", 1000.0);
    two["purchase_price"] = json!(18);
    two["notes"] = json!("from the sale");
    let (_, b) = call(&app, Method::POST, "/spools", Some(two)).await;
    let b_id = b["id"].as_str().unwrap().to_string();
    assert_eq!(a["filament_id"], b["filament_id"]);
    // Another color and another size aren't duplicates.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00c", 1000.0)),
    )
    .await;
    let mut big = new_spool("Red", "c00", 3000.0);
    big["initial_weight_g"] = json!(3000);
    call(&app, Method::POST, "/spools", Some(big)).await;
    // Nor is an open one: it's tracked by itself.
    let mut open = new_spool("Red", "c00", 600.0);
    open["status"] = json!("active");
    call(&app, Method::POST, "/spools", Some(open)).await;

    let (status, dups) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/duplicates"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dups}");
    let dups = dups.as_array().unwrap();
    assert_eq!(dups.len(), 1, "{dups:?}");
    assert_eq!(dups[0]["id"], b_id.as_str());

    // b's humidity reading and custom value move over.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{b_id}/humidity"),
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, field) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Dryer", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap();
    call(
        &app,
        Method::PUT,
        &format!("/spools/{b_id}/custom"),
        Some(json!({ field_id: "Sunlu" })),
    )
    .await;

    let (status, m) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [b_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["spool_count"], 2);
    assert_eq!(m["initial_weight_g"], 2000.0);
    assert_eq!(m["remaining_weight_g"], 2000.0);
    assert_eq!(m["spools_left"], 2);
    assert_eq!(m["purchase_price"], 38.0);
    assert_eq!(m["status"], "sealed");
    assert_eq!(m["label_code"], "R-1");
    assert_eq!(m["notes"], "from the sale");
    let (status, _) = call(&app, Method::GET, &format!("/spools/{b_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, h) = call(&app, Method::GET, &format!("/spools/{a_id}/humidity"), None).await;
    assert_eq!(h.as_array().unwrap().len(), 1, "{h}");
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "correction");
    assert_eq!(history[0]["delta_g"], 1000.0);
    assert_eq!(history[0]["note"], "Merged in 1 spool");
    assert!(m["custom"].to_string().contains("Sunlu"), "{m}");

    // Nothing left to merge; merging into itself or a different filament fails.
    let (_, dups) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/duplicates"),
        None,
    )
    .await;
    assert_eq!(dups.as_array().unwrap().len(), 0);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [a_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    let blue = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["color_name"] == "Blue")
        .unwrap()["id"]
        .clone();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [blue] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Merging entries priced differently, or not at all: a spool with no price
/// counts at the priced ones' average per gram, and only one currency adds up.
#[tokio::test]
async fn merging_prices() {
    let pool = test_db().await;
    let app = app(pool).await;
    let add = async |price: Option<f64>, currency: &str| {
        let mut body = new_spool("Red", "c00", 1000.0);
        body["purchase_price"] = json!(price);
        body["currency"] = json!(currency);
        let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
        s["id"].as_str().unwrap().to_string()
    };
    // Five at 20 and 25, four with no price: 9 spools, 110 for the five,
    // so 22 a spool, and 198 in all.
    let mut ids = Vec::new();
    for price in [
        Some(20.0),
        None,
        Some(25.0),
        None,
        Some(20.0),
        Some(20.0),
        None,
        Some(25.0),
        None,
    ] {
        ids.push(add(price, "USD").await);
    }
    let (status, m) = call(
        &app,
        Method::POST,
        &format!("/spools/{}/merge", ids[0]),
        Some(json!({ "spool_ids": ids[1..] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["spool_count"], 9);
    assert_eq!(m["purchase_price"], 198.0, "{m}");
    assert_eq!(m["currency"], "USD");

    // An entry with no price takes the currency of the priced ones.
    let none = add(None, "EUR").await;
    let mut ids = vec![none];
    ids.push(add(Some(30.0), "GBP").await);
    let (status, m) = call(
        &app,
        Method::POST,
        &format!("/spools/{}/merge", ids[0]),
        Some(json!({ "spool_ids": ids[1..] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["purchase_price"], 60.0, "{m}");
    assert_eq!(m["currency"], "GBP");

    // Prices in two currencies don't add up: nothing changes.
    let usd = add(Some(20.0), "USD").await;
    let eur = add(Some(18.0), "EUR").await;
    let (status, err) = call(
        &app,
        Method::POST,
        &format!("/spools/{usd}/merge"),
        Some(json!({ "spool_ids": [eur] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(err.to_string().contains("currencies"), "{err}");
    let (status, _) = call(&app, Method::GET, &format!("/spools/{eur}"), None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn filters_take_several_values() {
    let pool = test_db().await;
    let app = app(pool).await;
    let add = async |color: &str, brand: &str, material: &str, status: &str| {
        let mut body = new_spool(color, "#336699", 900.0);
        body["filament"]["brand_name"] = json!(brand);
        body["filament"]["material_code"] = json!(material);
        body["status"] = json!(status);
        let (code, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
        s
    };
    let bambu = add("Blue", "Bambu Lab", "PLA", "active").await;
    let elegoo = add("Grey", "Elegoo", "PETG", "drying").await;
    add("Green", "Sunlu", "PLA", "sealed").await;
    add("Black", "Elegoo", "PLA", "sealed").await;
    add("White", "Bambu Lab", "ABS", "empty").await;

    let colors = async |query: &str| {
        let (code, r) = call(&app, Method::GET, &format!("/spools?{query}"), None).await;
        assert_eq!(code, StatusCode::OK, "{query}: {r}");
        let mut c: Vec<String> = r
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["color_name"].as_str().unwrap().to_string())
            .collect();
        c.sort();
        c
    };
    assert_eq!(colors("status=active,drying").await, ["Blue", "Grey"]);
    let brands = format!(
        "brand_id={},{}",
        bambu["brand_id"].as_str().unwrap(),
        elegoo["brand_id"].as_str().unwrap()
    );
    // Empty spools stay hidden unless asked for.
    assert_eq!(colors(&brands).await, ["Black", "Blue", "Grey"]);
    // Bambu Lab and Elegoo that are open or drying.
    assert_eq!(
        colors(&format!("{brands}&status=active,drying")).await,
        ["Blue", "Grey"]
    );
    assert_eq!(colors(&format!("{brands}&status=sealed")).await, ["Black"]);
    assert_eq!(
        colors("material_family=petg,abs&include_empty=true").await,
        ["Grey", "White"]
    );
    // Naming the empty status is enough to see them.
    assert_eq!(colors("status=empty,drying").await, ["Grey", "White"]);
    // One value still works, and a blank list filters nothing.
    assert_eq!(colors("status=drying").await, ["Grey"]);
    assert_eq!(colors("status=&material=").await.len(), 4);

    let (code, _) = call(&app, Method::GET, "/spools?status=active,lost", None).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn filters_and_search() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "AMS Slot 2", "kind": "ams_slot" })),
    )
    .await;
    let mut body = new_spool("Jade White", "#F4F4F0", 800.0);
    body["location_id"] = loc["id"].clone();
    body["filament"]["material_code"] = json!("PLA");
    call(&app, Method::POST, "/spools", Some(body)).await;
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 900.0)),
    )
    .await;

    let count = |v: &Value| v.as_array().unwrap().len();
    let (_, r) = call(&app, Method::GET, "/spools?material=pla", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(&app, Method::GET, "/spools?material_family=PETG", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={}", loc["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(r[0]["location_name"], "AMS Slot 2");
    let (_, r) = call(&app, Method::GET, "/spools?q=jade", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(&app, Method::GET, "/spools?color=re", None).await;
    assert_eq!(r[0]["color_name"], "Red");
    // Wildcards in user input are literal.
    let (_, r) = call(&app, Method::GET, "/spools?q=%25", None).await;
    assert_eq!(count(&r), 0);

    // A search of several words finds the spools that have every word
    // somewhere, in any order: brand, material, color, product, label code,
    // lot number, notes or location.
    let (_, garage) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Garage", "kind": "other" })),
    )
    .await;
    let (status, bin) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Bin 7", "kind": "dry_box", "parent_id": garage["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bin}");
    let mut body = new_spool("Sky Blue", "#3090FF", 700.0);
    body["location_id"] = bin["id"].clone();
    body["filament"]["brand_name"] = json!("Polymaker");
    body["filament"]["material_code"] = json!("ASA");
    body["filament"]["product_name"] = json!("PolyLite");
    body["lot_number"] = json!("LOT-77");
    body["notes"] = json!("50%_off at the fair");
    let (status, blue) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{blue}");
    let found = |q: &'static str| {
        let app = app.clone();
        async move {
            let (status, r) = call(&app, Method::GET, &format!("/spools?q={q}"), None).await;
            assert_eq!(status, StatusCode::OK, "{q}: {r}");
            let mut colors: Vec<String> = r
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["color_name"].as_str().unwrap().to_string())
                .collect();
            colors.sort();
            colors
        }
    };
    assert_eq!(found("red%20petg").await, ["Red"]);
    assert_eq!(found("PETG%20%20red").await, ["Red"]);
    assert_eq!(found("bambu%20red").await, ["Red"]);
    assert_eq!(found("bambu+lab+hf").await, ["Jade White", "Red"]);
    assert_eq!(found("blue%20asa%20polymaker").await, ["Sky Blue"]);
    assert_eq!(found("red%20asa").await, [""; 0]);
    // One word still works as before.
    assert_eq!(found("bambu").await, ["Jade White", "Red"]);
    // A location's name, and for your own spools the ones it is inside.
    assert_eq!(found("ams").await, ["Jade White"]);
    assert_eq!(found("slot%20jade").await, ["Jade White"]);
    assert_eq!(found("ams%20red").await, [""; 0]);
    assert_eq!(found("bin").await, ["Sky Blue"]);
    assert_eq!(found("garage").await, ["Sky Blue"]);
    assert_eq!(found("garage%20blue").await, ["Sky Blue"]);
    assert_eq!(found("garage%20red").await, [""; 0]);
    // Lot number and notes, with % and _ taken as typed.
    assert_eq!(found("lot-77").await, ["Sky Blue"]);
    assert_eq!(found("50%25_off").await, ["Sky Blue"]);
    assert_eq!(found("%25%20fair").await, ["Sky Blue"]);
    assert_eq!(found("5_%25").await, [""; 0]);
    // Letters past A to Z match in either case, on every database.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("ÉCRU Ølive", "#E8DCC0", 600.0)),
    )
    .await;
    assert_eq!(found("%C3%A9cru").await, ["ÉCRU Ølive"]);
    assert_eq!(found("%C3%B8LIVE").await, ["ÉCRU Ølive"]);
    let (_, r) = call(&app, Method::GET, "/spools?color=%C3%A9cru", None).await;
    assert_eq!(r[0]["color_name"], "ÉCRU Ølive");
    // Regex characters are taken as typed too.
    assert_eq!(found(".*").await, [""; 0]);
    assert_eq!(found("(").await, [""; 0]);
    assert_eq!(found("50%25%25off").await, [""; 0]);
    assert_eq!(found("_").await, ["Sky Blue"]);
    // It combines with the other filters.
    let (_, r) = call(&app, Method::GET, "/spools?q=bambu%20hf&material=pla", None).await;
    assert_eq!(count(&r), 1);
    assert_eq!(r[0]["color_name"], "Jade White");
}

#[tokio::test]
async fn validation_errors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut bad = new_spool("Blue", "#0000FF", 1000.0);
    // A material is added by being used, but not one that can't be a code.
    bad["filament"]["material_code"] = json!("un/obtain(ium)");
    let (status, body) = call(&app, Method::POST, "/spools", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "bad_request");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("can't be a material code"), "{message}");

    let mut bad = new_spool("Blue", "#0000FF", 1000.0);
    bad["filament"]["nozzle_temp_min_c"] = json!(900);
    let (status, _) = call(&app, Method::POST, "/spools", Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = call(
        &app,
        Method::GET,
        "/spools/00000000-0000-0000-0000-000000000000",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000FF", 1000.0)),
    )
    .await;
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/spools/{}/weight", spool["id"].as_str().unwrap()),
        Some(json!({ "kind": "print", "delta_g": 25 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, _) = call(
        &app,
        Method::POST,
        "/filaments/parse-url",
        Some(json!({ "url": "http://127.0.0.1/admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn favorites_and_batch_changes() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (c, h) in [
        ("Red", "#FF0000"),
        ("Blue", "#0000FF"),
        ("Green", "#00FF00"),
    ] {
        let (_, s) = call(&app, Method::POST, "/spools", Some(new_spool(c, h, 800.0))).await;
        assert_eq!(s["favorite"], false);
        ids.push(s["id"].as_str().unwrap().to_string());
    }

    // Star one, and only it shows with the favorites filter.
    let (status, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/favorite", ids[0]),
        Some(json!({ "favorite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["favorite"], true);
    let (_, list) = call(&app, Method::GET, "/spools?favorite=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["color_name"], "Red");

    // Move two into a dry box, star them, and open them.
    let (_, boxes) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({ "name": "Box", "kind": "dry_box", "count": 1 })),
    )
    .await;
    let dry_box = boxes[0]["id"].clone();
    let two = json!([ids[1], ids[2]]);
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "move", "location_id": dry_box })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], 2);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "favorite", "favorite": true })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "status", "status": "active" })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={}", dry_box.as_str().unwrap()),
        None,
    )
    .await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .all(|s| s["status"] == "active" && s["favorite"] == true)
    );
    let (_, act) = call(&app, Method::GET, "/activity", None).await;
    assert!(
        act.to_string().contains("Box"),
        "moves are in the activity feed"
    );

    // Off the shelf again, and delete them; a spool that isn't there is named.
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "move", "location_id": null })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let gone = "00000000-0000-0000-0000-000000000001";
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [ids[1], ids[2], gone], "action": "delete" })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    assert_eq!(r["failed"][0]["id"], gone);
    assert_eq!(r["failed"][0]["error"], "spool not found");
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [], "action": "delete" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn acquisition_and_discount() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Defaults: bought, no discount.
    let (_, plain) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    assert_eq!(plain["acquisition"], "bought");
    assert_eq!(plain["discounted"], false);
    assert!(plain["discount_note"].is_null());

    // A discounted purchase keeps its note; a gift can have no price.
    let mut body = new_spool("Blue", "#0000FF", 1000.0);
    body["discounted"] = json!(true);
    body["discount_note"] = json!("  Black Friday, 30% off  ");
    body["vendor"] = json!("Micro Center");
    body["purchase_date"] = json!("2026-11-27");
    let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    assert_eq!(s["discount_note"], "Black Friday, 30% off");
    assert_eq!(s["vendor"], "Micro Center");
    assert_eq!(s["purchase_date"], "2026-11-27");

    let id = s["id"].as_str().unwrap();
    let edit = json!({
        "filament_id": s["filament_id"], "status": "sealed", "initial_weight_g": 1000,
        "currency": "USD", "acquisition": "gift", "vendor": "Sam",
        "discounted": false, "discount_note": "ignored without a discount"
    });
    let (status, g) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{g}");
    assert_eq!(g["acquisition"], "gift");
    assert!(g["purchase_price"].is_null());
    assert_eq!(g["discounted"], false);
    assert!(g["discount_note"].is_null());
    assert_eq!(g["is_refill"], false);

    // A refill, then edited back to a spool.
    assert_eq!(plain["is_refill"], false);
    let mut body = new_spool("Green", "#00FF00", 1000.0);
    body["is_refill"] = json!(true);
    let (status, r) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r["is_refill"], true);
    let rid = r["id"].as_str().unwrap();
    let (_, r) = call(&app, Method::GET, &format!("/spools/{rid}"), None).await;
    assert_eq!(r["is_refill"], true);
    let edit = json!({
        "filament_id": r["filament_id"], "status": "sealed", "initial_weight_g": 1000,
        "currency": "USD", "is_refill": false
    });
    let (status, r) = call(&app, Method::PUT, &format!("/spools/{rid}"), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["is_refill"], false);
}

/// Custom fields: define them, set values on spools, filter by them, and
/// they come back from a backup.
#[tokio::test]
async fn custom_fields() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, dryer) = call(&app, Method::POST, "/custom-fields", Some(json!({ "name": "Dryer", "kind": "choice", "choices": ["Sunlu S4", "Polymaker PolyDryer", "sunlu s4", " "] }))).await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    assert_eq!(dryer["choices"], json!(["Sunlu S4", "Polymaker PolyDryer"]));
    let (_, hours) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Print hours", "kind": "number", "sort_order": 1 })),
    )
    .await;
    let (_, shop) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Shop note", "kind": "text", "sort_order": 2 })),
    )
    .await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "dryer", "kind": "text" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Empty", "kind": "choice" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, a) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 1000.0)),
    )
    .await;
    let (_, b) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "#ffffff", 1000.0)),
    )
    .await;
    let (a, b) = (
        a["id"].as_str().unwrap().to_string(),
        b["id"].as_str().unwrap().to_string(),
    );
    let (dryer_id, hours_id, shop_id) = (
        dryer["id"].as_str().unwrap(),
        hours["id"].as_str().unwrap(),
        shop["id"].as_str().unwrap(),
    );

    let (status, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ dryer_id: "sunlu s4", hours_id: "12.50", shop_id: "Bought at the Fair" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let custom = s["custom"].as_array().unwrap();
    assert_eq!(custom.len(), 3);
    assert_eq!(custom[0]["name"], "Dryer");
    assert_eq!(custom[0]["value"], "Sunlu S4");
    assert_eq!(custom[1]["value"], "12.5");
    let (_, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{b}/custom"),
        Some(json!({ dryer_id: "Polymaker PolyDryer", hours_id: 3 })),
    )
    .await;
    assert_eq!(s["custom"][2]["value"], Value::Null);

    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ dryer_id: "Oven" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ hours_id: "lots" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Filters.
    let ids = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{dryer_id}=SUNLU%20S4"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![a.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{hours_id}=3.0"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![b.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{shop_id}=fair&field.{hours_id}=12.5"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![a.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{shop_id}=nope"),
        None,
    )
    .await;
    assert_eq!(ids(&l).len(), 0);
    // Together with a search of several words.
    for (words, found) in [("black%20bambu", 1), ("white%20bambu", 0)] {
        let (status, l) = call(
            &app,
            Method::GET,
            &format!("/spools?q={words}&field.{shop_id}=fair&field.{hours_id}=12.5"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{l}");
        assert_eq!(ids(&l).len(), found, "{words}");
    }
    let (status, _) = call(&app, Method::GET, "/spools?field.not-an-id=1", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Clearing a value, renaming, and deleting a field.
    let (_, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ shop_id: null })),
    )
    .await;
    assert_eq!(s["custom"][2]["value"], Value::Null);
    let (status, f) = call(
        &app,
        Method::PUT,
        &format!("/custom-fields/{hours_id}"),
        Some(json!({ "name": "Hours printed", "sort_order": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/custom-fields/{hours_id}"),
        Some(json!({ "name": "Hours", "kind": "text" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/custom-fields/{dryer_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, s) = call(&app, Method::GET, &format!("/spools/{a}"), None).await;
    let names: Vec<&str> = s["custom"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Shop note", "Hours printed"]);
    let (_, list) = call(&app, Method::GET, "/custom-fields", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn label_templates() {
    let pool = test_db().await;
    let st = state(pool);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;

    let design = json!({ "width_mm": 50, "height_mm": 30, "qr": "left", "lines": [{ "field": "color", "size": "lg", "bold": true }] });
    let (status, t) = call(
        &alice,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": " Shelf ", "design": design })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{t}");
    assert_eq!(t["name"], "Shelf");
    assert_eq!(t["design"], design);
    let uri = format!("/label-templates/{}", t["id"].as_str().unwrap());

    for (body, want) in [
        (
            json!({ "name": "shelf", "design": {} }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": " ", "design": {} }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "List", "design": [1, 2] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "Big", "design": { "x": "y".repeat(20_000) } }),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let (status, err) = call(&alice, Method::POST, "/label-templates", Some(body)).await;
        assert_eq!(status, want, "{err}");
    }

    // Each account has its own.
    let (_, list) = call(&bob, Method::GET, "/label-templates", None).await;
    assert_eq!(list, json!([]));
    let (status, _) = call(
        &bob,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Mine", "design": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": "Shelf", "design": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, t) = call(
        &alice,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Drawer", "design": { "qr": "none" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let (_, list) = call(&alice, Method::GET, "/label-templates", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Drawer");
    assert_eq!(list[0]["design"], json!({ "qr": "none" }));
    let (status, _) = call(&alice, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&alice, Method::GET, "/label-templates", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn a_scale_weighs_by_tag() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();

    // The first time, with what an OpenSpool tag holds and its serial number.
    let open = format!(r#"{{"protocol":"openspool","type":"PETG","rollcall_id":"{id}"}}"#);
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": open, "tag_uid": "04:a2:3b:4c", "weight_g": 1000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], true);
    assert_eq!(r["spool"]["remaining_weight_g"], 750.0);
    assert_eq!(r["spool"]["tag_uids"], json!(["04A23B4C"]));
    // Then by the serial number alone; the same reading again logs nothing.
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "04A23B4C", "weight_g": 1000.4 })),
    )
    .await;
    assert_eq!(r["changed"], false);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "04a23b4c", "weight_g": 900 })),
    )
    .await;
    assert_eq!(r["spool"]["remaining_weight_g"], 650.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "weigh_in");
    assert_eq!(history[0]["note"], "From the scale");

    // A link tag's address works too; unknown tags don't.
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": format!("https://r.example/spools/{id}"), "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "DEADBEEF", "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A tag linked on the spool page works too, and the scale moves a tag
    // to the spool it's sent with, keeping the spool's other tags.
    let (_, other) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 800.0)),
    )
    .await;
    let other = other["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/tags"),
        Some(json!({ "uid": "0102" })),
    )
    .await;
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "01:02", "weight_g": 870 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spool"]["id"], json!(id));
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": other, "tag_uid": "04A23B4C", "weight_g": 1000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spool"]["tag_uids"], json!(["04A23B4C"]));
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(s["tag_uids"], json!(["0102"]));
}

#[tokio::test]
async fn taking_one_spool_out() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut four = new_spool("Pine green", "2e5", 0.0);
    four.as_object_mut().unwrap().remove("remaining_weight_g");
    four["initial_weight_g"] = json!(4000);
    four["spool_count"] = json!(4);
    let (_, four) = call(&app, Method::POST, "/spools", Some(four)).await;
    let id = four["id"].as_str().unwrap().to_string();

    // Opening one of a sealed entry takes it out, with the changes made.
    let open = json!({
        "filament_id": four["filament_id"], "status": "drying", "initial_weight_g": 4000,
        "tare_weight_g": 255, "is_refill": true, "currency": "USD", "spool_count": 4
    });
    let (status, opened) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(open)).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let opened_id = opened["id"].as_str().unwrap().to_string();
    assert_ne!(opened_id, id);
    assert_eq!(opened["spool_count"], 1);
    assert_eq!(opened["status"], "drying");
    assert_eq!(opened["is_refill"], true);
    assert_eq!(opened["tare_weight_g"], 255.0);
    assert_eq!(opened["initial_weight_g"], 1000.0);
    assert_eq!(opened["remaining_weight_g"], 1000.0);
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(rest["spool_count"], 3, "{rest}");
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["is_refill"], false);
    assert_eq!(rest["remaining_weight_g"], 3000.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["delta_g"], -1000.0, "{history}");
    assert_eq!(history[0]["note"], "Took one spool out into its own entry");

    // When the changes are refused, nothing is taken out: no stray entry,
    // and the three are still together with their history as it was.
    let refused = json!({
        "filament_id": four["filament_id"], "status": "active", "initial_weight_g": 3000,
        "tare_weight_g": 255, "currency": "U$D", "spool_count": 3
    });
    let (status, body) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(refused)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (_, all) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2, "{all}");
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(rest["spool_count"], 3, "{rest}");
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["remaining_weight_g"], 3000.0);
    let (_, after) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(after, history);

    // Take one out by hand: of an entry with one in use, that one goes, with
    // what's left of it, and the rest are sealed.
    let mut two = new_spool("Black", "000", 1600.0);
    two["initial_weight_g"] = json!(2000);
    two["spool_count"] = json!(2);
    two["status"] = json!("active");
    let (_, two) = call(&app, Method::POST, "/spools", Some(two)).await;
    let two_id = two["id"].as_str().unwrap().to_string();
    let (status, taken) = call(&app, Method::POST, &format!("/spools/{two_id}/split"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{taken}");
    assert_eq!(taken["remaining_weight_g"], 600.0);
    assert_eq!(taken["status"], "active");
    let (_, left) = call(&app, Method::GET, &format!("/spools/{two_id}"), None).await;
    assert_eq!(left["spool_count"], 1);
    assert_eq!(left["remaining_weight_g"], 1000.0);
    assert_eq!(left["status"], "sealed");

    // One spool can't be split.
    let (status, _) = call(&app, Method::POST, &format!("/spools/{two_id}/split"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, feed) = call(&app, Method::GET, "/activity", None).await;
    assert!(feed.to_string().contains("\"split\""), "{feed}");
    // Each entry carries its spool's color, for the swatch beside it.
    let split = feed
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["action"] == "split")
        .unwrap();
    assert!(left["color_hex"].is_string(), "{left}");
    assert_eq!(split["color_hex"], left["color_hex"], "{split}");
}

#[tokio::test]
async fn reusable_spools() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, elegoo) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": " Elegoo reusable spool ", "weight_g": 250.04})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{elegoo}");
    assert_eq!(elegoo["name"], "Elegoo reusable spool");
    assert_eq!(elegoo["weight_g"], 250.0);
    let (status, _) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": "Polymaker", "weight_g": 140})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    for taken in ["ELEGOO reusable SPOOL", "bambu lab REUSABLE spool"] {
        let (status, err) = call(
            &app,
            Method::POST,
            "/reusable-spools",
            Some(json!({"name": taken, "weight_g": 1})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{err}");
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": "Bad", "weight_g": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, list) = call(&app, Method::GET, "/reusable-spools", None).await;
    let names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].clone())
        .collect();
    // Bambu Lab's, Marswork's and Sunlu's reusable spools come with the list.
    assert_eq!(
        names,
        vec![
            json!("Bambu Lab reusable spool"),
            json!("Elegoo reusable spool"),
            json!("Marswork reusable spool"),
            json!("Polymaker"),
            json!("Sunlu reusable spool")
        ]
    );
    assert_eq!(list[0]["weight_g"], 255.0);
    assert_eq!(list[2]["weight_g"], 203.0);
    assert_eq!(list[4]["weight_g"], 180.0);

    let id = elegoo["id"].as_str().unwrap();
    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/reusable-spools/{id}"),
        Some(json!({"name": "Elegoo", "weight_g": 248.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["weight_g"], 248.5);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/reusable-spools/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/reusable-spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);

    // The built-in empty weights of regular spools, from spoolz.
    let (status, known) = call(&app, Method::GET, "/spool-weights", None).await;
    assert_eq!(status, StatusCode::OK);
    let known = known.as_array().unwrap();
    assert!(known.len() > 50);
    assert!(
        known
            .iter()
            .all(|k| k["name"].is_string() && k["weight_g"].as_f64().unwrap() > 0.0)
    );
}

/// Changing the filament for one spool only: it gets a filament of its own
/// with the change, and a later spool changed the same way joins that one.
#[tokio::test]
async fn a_filament_changed_for_one_spool_only() {
    let pool = test_db().await;
    let app = app(pool).await;
    let add = async || {
        let (status, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool("Black", "111", 1000.0)),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
        s
    };
    let (a, b, c) = (add().await, add().await, add().await);
    let shared = a["filament_id"].clone();
    assert_eq!(b["filament_id"], shared);
    let mut matte = new_spool("Black", "111", 1000.0)["filament"].clone();
    matte["finish"] = json!("matte");
    matte["nozzle_temp_min_c"] = json!(240);

    let (status, got) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/filament", a["id"].as_str().unwrap()),
        Some(matte.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["finish"], "matte", "{got}");
    assert_ne!(got["filament_id"], shared);
    let own = got["filament_id"].clone();
    let (_, f) = call(
        &app,
        Method::GET,
        &format!("/filaments/{}", own.as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(f["nozzle_temp_min_c"], 240, "{f}");
    // The others keep the filament as it was.
    let (_, old) = call(
        &app,
        Method::GET,
        &format!("/filaments/{}", shared.as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(old["finish"], Value::Null, "{old}");
    assert_eq!(old["nozzle_temp_min_c"], 230, "{old}");

    // Another spool made matte the same way joins it, as it is.
    matte["nozzle_temp_min_c"] = json!(235);
    let (status, got) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/filament", b["id"].as_str().unwrap()),
        Some(matte),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["filament_id"], own);
    let (_, f) = call(
        &app,
        Method::GET,
        &format!("/filaments/{}", own.as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(f["nozzle_temp_min_c"], 240, "{f}");
    let (_, left) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", c["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(left["filament_id"], shared);

    // A change that leaves it the same filament is for every spool of it.
    let mut hotter = new_spool("Black", "111", 1000.0)["filament"].clone();
    hotter["nozzle_temp_min_c"] = json!(245);
    let (status, err) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/filament", c["id"].as_str().unwrap()),
        Some(hotter),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(err.to_string().contains("same filament"), "{err}");

    // A new spool in matte goes with the matte one, and one with no finish
    // with the plain one.
    let mut body = new_spool("Black", "111", 1000.0);
    body["filament"]["finish"] = json!("matte");
    let (_, d) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(d["filament_id"], own, "{d}");
    let e = add().await;
    assert_eq!(e["filament_id"], shared, "{e}");
    // No finish is Standard, a finish of its own: a glossy spool is another
    // filament, and so are a Standard and a silk one beside a matte one.
    let grey = |finish: Value| {
        let mut body = new_spool("Grey", "888", 1000.0);
        body["filament"]["finish"] = finish;
        body
    };
    let (_, m) = call(&app, Method::POST, "/spools", Some(grey(json!("matte")))).await;
    let (_, n) = call(&app, Method::POST, "/spools", Some(grey(Value::Null))).await;
    assert_ne!(n["filament_id"], m["filament_id"], "{n}");
    let mut body = new_spool("Black", "111", 1000.0);
    body["filament"]["finish"] = json!("glossy");
    let (_, g) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_ne!(g["filament_id"], shared, "{g}");
    assert_ne!(g["filament_id"], own, "{g}");
    let (_, k) = call(&app, Method::POST, "/spools", Some(grey(json!("silk")))).await;
    assert_ne!(k["filament_id"], m["filament_id"], "{k}");

    // Making the matte filament plain again, for all its spools, would make
    // it the plain one: that says so.
    let mut plain = new_spool("Black", "111", 1000.0)["filament"].clone();
    plain["finish"] = Value::Null;
    let (status, err) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{}", own.as_str().unwrap()),
        Some(plain),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{err}");
    assert!(err.to_string().contains("already have"), "{err}");

    let (status, _) = call(
        &app,
        Method::PUT,
        "/spools/00000000-0000-0000-0000-000000000000/filament",
        Some(new_spool("Black", "111", 1000.0)["filament"].clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A filament of its own for one spool keeps the reorder level and tuned
/// settings it had. Its product page stays with the original, until a new
/// spool of it comes with that page. One of either finish joins its own.
#[tokio::test]
async fn a_filament_of_its_own_keeps_its_settings() {
    let pool = test_db().await;
    let app = app(pool).await;
    let page = "https://example.com/black-pla";
    let spool = |finish: Value| {
        let mut body = new_spool("Black", "111", 1000.0);
        body["filament"]["finish"] = finish;
        body["filament"]["source_url"] = json!(page);
        body
    };
    let (status, a) = call(&app, Method::POST, "/spools", Some(spool(Value::Null))).await;
    assert_eq!(status, StatusCode::CREATED, "{a}");
    let plain = a["filament_id"].as_str().unwrap().to_string();
    let (status, f) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{plain}/reorder"),
        Some(json!({ "reorder_below": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    let (status, t) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{plain}/tuned"),
        Some(json!({ "nozzle_temp_c": 215, "notes": "dialled in" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");

    let (status, got) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/filament", a["id"].as_str().unwrap()),
        Some(spool(json!("matte"))["filament"].clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let matte = got["filament_id"].as_str().unwrap().to_string();
    assert_ne!(matte, plain);
    let (_, f) = call(&app, Method::GET, &format!("/filaments/{matte}"), None).await;
    assert_eq!(f["reorder_below"], 2, "{f}");
    assert_eq!(f["source_url"], Value::Null, "{f}");
    for id in [&matte, &plain] {
        let (_, tuned) = call(&app, Method::GET, &format!("/filaments/{id}/tuned"), None).await;
        let tuned = tuned.as_array().unwrap();
        assert_eq!(tuned.len(), 1, "{id}: {tuned:?}");
        assert_eq!(tuned[0]["nozzle_temp_c"], 215);
        assert_eq!(tuned[0]["notes"], "dialled in");
    }

    // Both are on the page; the finish decides.
    for _ in 0..3 {
        let (status, m) = call(&app, Method::POST, "/spools", Some(spool(json!("matte")))).await;
        assert_eq!(status, StatusCode::CREATED, "{m}");
        assert_eq!(m["filament_id"], matte.as_str());
        let (status, p) = call(&app, Method::POST, "/spools", Some(spool(Value::Null))).await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        assert_eq!(p["filament_id"], plain.as_str());
    }
    let (_, f) = call(&app, Method::GET, &format!("/filaments/{matte}"), None).await;
    assert_eq!(f["source_url"], page, "{f}");
    // A finish of neither is a filament of its own.
    let (_, g) = call(&app, Method::POST, "/spools", Some(spool(json!("glossy")))).await;
    assert_ne!(g["filament_id"], plain.as_str(), "{g}");
    assert_ne!(g["filament_id"], matte.as_str(), "{g}");
}

/// The brand filter lists the brands you have a spool of: one whose last
/// spool moved to another brand drops out, though `/brands` keeps it.
#[tokio::test]
async fn brands_in_use() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, s) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "111", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    let names = async |uri: &str| {
        let (status, list) = call(&app, Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        list.as_array()
            .unwrap()
            .iter()
            .map(|b| b["name"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names("/brands?used=true").await, ["Bambu Lab"]);

    let mut f = new_spool("Black", "111", 1000.0)["filament"].clone();
    f["brand_name"] = json!("Insologic");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{}", s["filament_id"].as_str().unwrap()),
        Some(f),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(names("/brands?used=true").await, ["Insologic"]);
    let all = names("/brands").await;
    assert!(all.contains(&"Bambu Lab".to_string()), "{all:?}");
}
