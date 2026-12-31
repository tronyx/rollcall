//! Separate inventories and shared locations.

use super::*;

#[tokio::test]
async fn a_swap_stays_inside_what_is_shared() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut locs = Vec::new();
    for name in ["Slot", "Rack", "Private"] {
        let (_, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf", "capacity": 1 })),
        )
        .await;
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let mut ids = Vec::new();
    for (color, loc) in [("Red", &locs[0]), ("Blue", &locs[1])] {
        let mut body = new_spool(color, "#123456", 500.0);
        body["location_id"] = json!(loc);
        let (_, s) = call(&alice, Method::POST, "/spools", Some(body)).await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let share = |loc: String, access: &'static str| {
        let alice = alice.clone();
        async move {
            call(
                &alice,
                Method::PUT,
                &format!("/locations/{loc}/shares"),
                Some(json!({ "username": "bob", "access": access })),
            )
            .await
        }
    };
    share(locs[0].clone(), "edit").await;
    share(locs[1].clone(), "view").await;
    let swap = json!({ "location_id": locs[0], "occupants": "swap" });
    let uri = format!("/spools/{}/move", ids[1]);

    // Blue is only Bob's to look at: he can't move it at all.
    let (status, _) = call(&bob, Method::POST, &uri, Some(swap.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // With both shared to edit he can swap them, but not push the one
    // there out to a place of Alice's he can't put spools in, or to none.
    share(locs[1].clone(), "edit").await;
    for to in [json!(locs[2]), json!(null)] {
        let (status, refused) = call(
            &bob,
            Method::POST,
            &uri,
            Some(json!({ "location_id": locs[0], "occupants": "move", "occupants_to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    }
    let (_, red) = call(&alice, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(red["location_id"], locs[0].as_str());
    let (status, moved) = call(&bob, Method::POST, &uri, Some(swap)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["spool"]["location_id"], locs[0].as_str());
    assert_eq!(moved["moved_out"][0]["location_id"], locs[1].as_str());
}

#[tokio::test]
async fn separate_inventories_and_shared_locations() {
    let pool = test_db().await;
    // Data from before accounts belongs to the first account.
    pool.run(
        rollcall::db::q(
            "INSERT INTO locations (id, name, kind, created_at, updated_at) \
             VALUES ($1, 'Old shelf', 'shelf', $2, $2)",
        )
        .bind(rollcall::db::new_id())
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, bob_id) = as_user(&pool, "bob").await;
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    assert_eq!(locs[0]["name"], "Old shelf");
    assert_eq!(locs[0]["access"], "owner");
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    assert_eq!(locs.as_array().unwrap().len(), 1, "only his own shelf");

    // Alice's spool in her location is invisible to Bob.
    let (_, shelf) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Black", "000", 800.0);
    body["location_id"] = json!(shelf_id);
    body["label_code"] = json!("R-1");
    let (status, spool) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["access"], "owner");
    assert!(spool["owner_username"].is_null());
    let spool_uri = format!("/spools/{}", spool["id"].as_str().unwrap());
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();

    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    let (status, _) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 0);

    // Bob's own copy of the same filament and label code is his own.
    let mut body = new_spool("Black", "000", 500.0);
    body["label_code"] = json!("R-1");
    let (status, bobs) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{bobs}");
    assert_ne!(bobs["filament_id"].as_str().unwrap(), filament_id);
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/filaments/{filament_id}"),
        Some(json!({ "brand_name": "x", "material_code": "PLA", "color_name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut body = new_spool("White", "fff", 500.0);
    body["location_id"] = json!(shelf_id);
    let (status, _) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not his location");

    // Shared to view: Bob sees the spool but can't change it.
    let shares = format!("/locations/{shelf_id}/shares");
    let (status, _) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "nobody", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, list) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "BOB", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list[0]["username"], "bob");
    let (status, _) = call(&bob, Method::GET, &shares, None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "only the owner sees the shares"
    );
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    // His own shelf comes first.
    assert_eq!(locs[1]["name"], "Rack");
    assert_eq!(locs[1]["access"], "view");
    assert_eq!(locs[1]["owner_username"], "alice");
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    let shelf = locs
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "Rack")
        .unwrap();
    assert_eq!(shelf["share_count"], 1);

    let (status, seen) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seen["access"], "view");
    assert_eq!(seen["owner_username"], "alice");
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}/tuned"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -10 });
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/weight"),
        Some(deduct.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/humidity"),
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/photos?spool_id={}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Shared to edit: Bob can use and add spools there; they stay Alice's.
    call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    let (status, change) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/weight"),
        Some(deduct),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert_eq!(change["spool"]["remaining_weight_g"], 790.0);
    let mut body = new_spool("White", "fff", 500.0);
    body["location_id"] = json!(shelf_id);
    let (status, added) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["access"], "edit");
    assert_eq!(added["owner_username"], "alice");
    let (status, mine) = call(
        &alice,
        Method::GET,
        &format!("/spools/{}", added["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine["access"], "owner");

    let (_, current) = call(&bob, Method::GET, &spool_uri, None).await;
    let mut edit = current.clone();
    edit["location_id"] = Value::Null;
    let (status, _) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "can't take it out of the share"
    );
    let mut edit = current.clone();
    let (_, bob_box) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Bob's box" })),
    )
    .await;
    edit["location_id"] = bob_box["id"].clone();
    edit["notes"] = json!("used by Bob");
    let (status, saved) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{saved}");
    let mut edit = current.clone();
    edit["notes"] = json!("used by Bob");
    let (status, saved) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["notes"], "used by Bob");
    let (status, _) = call(&bob, Method::DELETE, &spool_uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Settings are per account.
    call(
        &bob,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 900, "default_currency": "EUR" })),
    )
    .await;
    let (_, a) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(a["low_stock_threshold_g"], 200.0);
    assert_eq!(a["default_currency"], "USD");

    // Bob can leave; Alice can stop sharing.
    let (status, _) = call(&bob, Method::DELETE, &format!("{shares}/{bob_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    let (status, _) = call(&alice, Method::DELETE, &format!("{shares}/{bob_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

/// A share on one location says nothing about the owner's other spools:
/// with an edit share on the dry box, a spool on the unshared shelf can be
/// neither read nor changed.
#[tokio::test]
async fn a_share_reaches_only_its_own_location() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut places = Vec::new();
    for name in ["Dry box", "Rack"] {
        let (status, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        places.push(l["id"].as_str().unwrap().to_string());
    }
    let (dry_box, shelf) = (&places[0], &places[1]);
    let mut body = new_spool("Black", "000", 570.0);
    body["location_id"] = json!(shelf);
    body["label_code"] = json!("PRIVATE-1");
    let (status, private) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{private}");
    let private_id = private["id"].as_str().unwrap().to_string();
    let uri = format!("/spools/{private_id}");
    // One with no location at all, and one Bob may really use.
    let (_, loose) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "888", 400.0)),
    )
    .await;
    let loose_uri = format!("/spools/{}", loose["id"].as_str().unwrap());
    let mut body = new_spool("White", "fff", 900.0);
    body["location_id"] = json!(dry_box);
    let (_, lent) = call(&alice, Method::POST, "/spools", Some(body)).await;
    let lent_uri = format!("/spools/{}", lent["id"].as_str().unwrap());
    let (_, field) = call(
        &alice,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Shelf row", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap().to_string();

    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{dry_box}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The share works where it was given.
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -1 });
    let (status, change) = call(
        &bob,
        Method::POST,
        &format!("{lent_uri}/weight"),
        Some(deduct.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    // Everything else of Alice's is not there for Bob: reads first.
    for path in [
        uri.clone(),
        format!("{uri}/weight-events"),
        format!("{uri}/humidity"),
        format!("{uri}/duplicates"),
        format!("/photos?spool_id={private_id}"),
        loose_uri.clone(),
    ] {
        let (status, body) = call(&bob, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "GET {path}: {body}");
    }

    // ... then every way of changing a spool.
    let mut edit = private.clone();
    edit["notes"] = json!("Bob was here");
    let writes = [
        (Method::POST, format!("{uri}/weight"), Some(deduct.clone())),
        (
            Method::POST,
            format!("{uri}/weight"),
            Some(json!({ "kind": "print", "delta_g": -5, "print_name": "Benchy" })),
        ),
        (
            Method::POST,
            format!("{uri}/weight"),
            Some(json!({ "kind": "weigh_in", "gross_reading_g": 300 })),
        ),
        (Method::PUT, uri.clone(), Some(edit)),
        (
            Method::PUT,
            format!("{uri}/favorite"),
            Some(json!({ "favorite": true })),
        ),
        (
            Method::POST,
            format!("{uri}/humidity"),
            Some(json!({ "humidity_pct": 30 })),
        ),
        (
            Method::PUT,
            format!("{uri}/custom"),
            Some(json!({ field_id.as_str(): "B2" })),
        ),
        (Method::POST, format!("{uri}/split"), None),
        (
            Method::POST,
            format!("{uri}/merge"),
            Some(json!({ "spool_ids": [loose["id"]] })),
        ),
        (Method::DELETE, format!("{uri}/printer-tag"), None),
        (
            Method::POST,
            "/spools/scale".to_string(),
            Some(json!({ "spool": private_id, "weight_g": 300 })),
        ),
        (
            Method::POST,
            "/spools/scale".to_string(),
            Some(json!({ "spool": "PRIVATE-1", "weight_g": 300 })),
        ),
        (Method::DELETE, uri.clone(), None),
        (
            Method::POST,
            format!("{loose_uri}/weight"),
            Some(deduct.clone()),
        ),
        (Method::DELETE, loose_uri.clone(), None),
    ];
    for (method, path, body) in writes {
        let (status, answer) = call(&bob, method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
    }
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";
    let (status, answer) =
        upload(&bob, &[("spool_id", &private_id)], Some(("mine.png", png))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
    let (status, answer) = call(
        &bob,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [private_id], "action": "favorite", "favorite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["changed"], 0, "{answer}");

    // Nothing moved: same weight, no history, no star, no notes, no photo.
    let (status, now) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(now["remaining_weight_g"], 570.0);
    assert_eq!(now["favorite"], false);
    assert_eq!(now["updated_at"], private["updated_at"]);
    assert!(now["notes"].is_null(), "{now}");
    let (_, events) = call(&alice, Method::GET, &format!("{uri}/weight-events"), None).await;
    assert!(
        events
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] == "initial"),
        "{events}"
    );
    let (_, readings) = call(&alice, Method::GET, &format!("{uri}/humidity"), None).await;
    assert_eq!(readings.as_array().unwrap().len(), 0);
    let (_, photos) = call(
        &alice,
        Method::GET,
        &format!("/photos?spool_id={private_id}"),
        None,
    )
    .await;
    assert_eq!(photos.as_array().unwrap().len(), 0);
    let (_, still) = call(&alice, Method::GET, &loose_uri, None).await;
    assert_eq!(still["remaining_weight_g"], 400.0);
}

#[tokio::test]
async fn a_viewer_gets_no_prices_and_stats_tell_shared_from_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (carol, _) = as_user(&pool, "carol").await;
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Black", "000", 800.0);
    body["location_id"] = json!(shelf_id);
    body["discounted"] = json!(true);
    body["discount_note"] = json!("Black Friday");
    body["vendor"] = json!("the shop");
    // Two spools in one entry: both count.
    body["spool_count"] = json!(2);
    body["initial_weight_g"] = json!(2000);
    body["remaining_weight_g"] = json!(1800);
    let (status, spool) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["purchase_price"], 19.99);
    let uri = format!("/spools/{}", spool["id"].as_str().unwrap());
    let shares = format!("/locations/{shelf_id}/shares");
    for (who, access) in [("bob", "view"), ("carol", "edit")] {
        let (status, _) = call(
            &alice,
            Method::PUT,
            &shares,
            Some(json!({ "username": who, "access": access })),
        )
        .await;
        assert!(status.is_success());
    }

    // Looking only: what Alice paid is not Bob's to see, in the list or alone.
    let (_, seen) = call(&bob, Method::GET, &uri, None).await;
    assert_eq!(seen["access"], "view");
    assert_eq!(seen["owner_username"], "alice");
    assert!(seen["purchase_price"].is_null(), "{seen}");
    assert_eq!(seen["discounted"], false);
    assert!(seen["discount_note"].is_null());
    assert_eq!(seen["remaining_weight_g"], 1800.0);
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert!(list[0]["purchase_price"].is_null(), "{list}");
    // Someone who may edit it sends the whole spool back, price included.
    let (_, seen) = call(&carol, Method::GET, &uri, None).await;
    assert_eq!(seen["access"], "edit");
    assert_eq!(seen["purchase_price"], 19.99);
    assert_eq!(seen["discount_note"], "Black Friday");
    // And Alice still sees her own.
    let (_, own) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(own["purchase_price"], 19.99);

    // The totals say how much of what Bob sees is someone else's.
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["shared_spools_in_stock"], 2);
    assert_eq!(stats["remaining_kg"], 1.8);
    assert_eq!(stats["shared_remaining_kg"], 1.8);
    call(
        &bob,
        Method::POST,
        "/spools",
        Some(new_spool("White", "fff", 500.0)),
    )
    .await;
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 3);
    assert_eq!(stats["shared_spools_in_stock"], 2);
    assert_eq!(stats["remaining_kg"], 2.3);
    assert_eq!(stats["shared_remaining_kg"], 1.8);
    let (_, stats) = call(&alice, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["shared_spools_in_stock"], 0);
    assert_eq!(stats["shared_remaining_kg"], 0.0);
}

/// The counts and weights by material cover the same spools as the totals:
/// every roll of an entry, shared spools too, nothing empty or archived.
#[tokio::test]
async fn stats_by_material_add_up_to_the_totals() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    let shelf = shelf["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{shelf}/shares"),
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    assert!(status.is_success());

    let of = |material: &str, weight: f64| {
        let mut s = new_spool(material, "#112233", weight);
        s["filament"]["material_code"] = json!(material);
        s
    };
    // Alice shares one PLA and one TPU.
    for material in ["PLA", "TPU"] {
        let mut s = of(material, 400.25);
        s["location_id"] = json!(shelf);
        let (status, s) = call(&alice, Method::POST, "/spools", Some(s)).await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
    }
    // Bob: two PLA entries (one of three rolls, one roll used up), a PLA+,
    // and an empty and an archived spool that count nowhere.
    let mut several = of("PLA", 1700.5);
    several["initial_weight_g"] = json!(3000);
    several["spool_count"] = json!(3);
    for s in [several, of("PLA", 333.33), of("PLA+", 1000.0)] {
        let (status, s) = call(&bob, Method::POST, "/spools", Some(s)).await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
    }
    for status in ["empty", "archived"] {
        let (code, s) = call(&bob, Method::POST, "/spools", Some(of("ABS", 500.0))).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
        let (code, s) = call(
            &bob,
            Method::PUT,
            &format!("/spools/{}", s["id"].as_str().unwrap()),
            Some(json!({
                "filament_id": s["filament_id"], "status": status,
                "initial_weight_g": 1000, "tare_weight_g": 250, "currency": "USD"
            })),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{s}");
        assert_eq!(s["status"], status);
    }

    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["by_material"],
        json!([
            { "material": "PLA", "spools": 4, "remaining_g": 2434.08,
              "shared_spools": 1, "shared_remaining_g": 400.25 },
            { "material": "PLA+", "spools": 1, "remaining_g": 1000.0,
              "shared_spools": 0, "shared_remaining_g": 0.0 },
            { "material": "TPU", "spools": 1, "remaining_g": 400.25,
              "shared_spools": 1, "shared_remaining_g": 400.25 },
        ]),
        "{stats}"
    );
    assert_eq!(stats["spools_in_stock"], 6);
    assert_eq!(stats["shared_spools_in_stock"], 2);
    assert_eq!(stats["remaining_kg"], 3.83);
    assert_eq!(stats["shared_remaining_kg"], 0.8);
}

/// Several shares at different levels: each spool is judged by the share on
/// its own location, whichever was made first.
#[tokio::test]
async fn each_share_keeps_its_own_level() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (carol, _) = as_user(&pool, "carol").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -10 });

    // In both orders: view then edit from Alice, edit then view from Carol.
    for (owner, levels) in [(&alice, ["view", "edit"]), (&carol, ["edit", "view"])] {
        let mut spools = Vec::new();
        for (i, level) in levels.iter().enumerate() {
            let (_, place) = call(
                owner,
                Method::POST,
                "/locations",
                Some(json!({ "name": format!("Box {i}") })),
            )
            .await;
            let place_id = place["id"].as_str().unwrap();
            let mut body = new_spool("Black", "000", 800.0);
            body["location_id"] = json!(place_id);
            let (status, spool) = call(owner, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{spool}");
            let (status, _) = call(
                owner,
                Method::PUT,
                &format!("/locations/{place_id}/shares"),
                Some(json!({ "username": "bob", "access": level })),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            spools.push((format!("/spools/{}", spool["id"].as_str().unwrap()), *level));
        }
        for (uri, level) in spools {
            let (status, seen) = call(&bob, Method::GET, &uri, None).await;
            assert_eq!(status, StatusCode::OK, "{seen}");
            assert_eq!(seen["access"], level);
            let (status, change) = call(
                &bob,
                Method::POST,
                &format!("{uri}/weight"),
                Some(deduct.clone()),
            )
            .await;
            let (status_fav, _) = call(
                &bob,
                Method::PUT,
                &format!("{uri}/favorite"),
                Some(json!({ "favorite": true })),
            )
            .await;
            let (_, after) = call(owner, Method::GET, &uri, None).await;
            if level == "edit" {
                assert_eq!(status, StatusCode::OK, "{change}");
                assert_eq!(status_fav, StatusCode::OK);
                assert_eq!(after["remaining_weight_g"], 790.0);
                assert_eq!(after["favorite"], true);
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{change}");
                assert_eq!(status_fav, StatusCode::FORBIDDEN);
                assert_eq!(after["remaining_weight_g"], 800.0);
                assert_eq!(after["favorite"], false);
            }
        }
    }
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4, "{list}");
}
