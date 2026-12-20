//! The shelf and the printers: filament only comes off a spool that's in a
//! printer slot; everything else is on the shelf.

use super::*;

#[tokio::test]
async fn spools_come_off_the_shelf_into_a_printer_and_back() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;

    // The shelf is made the first time it's asked for, then stays the same.
    let (status, shelf) = call(&app, Method::POST, "/locations/shelf", None).await;
    assert_eq!(status, StatusCode::OK, "{shelf}");
    assert_eq!(shelf["name"], "Shelf");
    assert_eq!(shelf["kind"], "shelf");
    let (_, again) = call(&app, Method::POST, "/locations/shelf", None).await;
    assert_eq!(again["id"], shelf["id"]);

    // Three sealed spools of Ivory White on the shelf.
    let mut body = new_spool("Ivory White", "#fffff0", 3000.0);
    body["initial_weight_g"] = json!(3000);
    body["spool_count"] = json!(3);
    body["status"] = json!("sealed");
    body["location_id"] = shelf["id"].clone();
    let (status, group) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{group}");
    let group_id = group["id"].as_str().unwrap().to_string();
    assert_eq!(group["in_printers"], json!([]));

    // With no printers there are no slots, so a quick deduct still works.
    let weight = format!("/spools/{group_id}/weight");
    let (status, _) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // With one, filament doesn't come off a spool on the shelf.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P3C" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (status, err) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -10 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{err}");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("isn't loaded in a printer")
    );
    // Weighing it, or setting what's left, still works.
    let (status, _) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Into a slot goes one spool, as its own entry; the rest stay put.
    let one = put_in_printer(&app, &printer_id, 2, &group_id).await;
    assert_ne!(one, group_id);
    let (_, one_spool) = call(&app, Method::GET, &format!("/spools/{one}"), None).await;
    assert_eq!(one_spool["spool_count"], 1);
    assert_eq!(one_spool["in_printers"][0]["printer_name"], "P3C");
    assert_eq!(one_spool["in_printers"][0]["slot"], 2);
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{group_id}"), None).await;
    assert_eq!(rest["spool_count"], 2);
    assert_eq!(rest["in_printers"], json!([]));

    // Filament comes off the one in the printer.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{one}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Back to the shelf: out of the printer, onto the shelf.
    let (status, back) = call(
        &app,
        Method::POST,
        &format!("/spools/{one}/shelf"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["in_printers"], json!([]));
    assert_eq!(back["location_id"], shelf["id"]);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{one}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -10 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Someone else's spool can't be shelved.
    let (bob, _) = as_user(&pool, "bob").await;
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/spools/{one}/shelf"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn back_to_shelf_puts_a_spool_back_where_it_lives() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, shelf) = call(&app, Method::POST, "/locations/shelf", None).await;
    let (status, dry_box) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry box 1", "kind": "dry_box", "parent_id": shelf["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dry_box}");
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P1S" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Jade White", "#f0f0f0", 1000.0);
    body["location_id"] = dry_box["id"].clone();
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let id = spool["id"].as_str().unwrap().to_string();

    // Loaded and taken out again, it goes back to its dry box, not the
    // bare Shelf.
    let id = put_in_printer(&app, &printer_id, 1, &id).await;
    let (status, back) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/shelf"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["in_printers"], json!([]));
    assert_eq!(back["location_id"], dry_box["id"]);

    // Asked for somewhere else, it goes there.
    put_in_printer(&app, &printer_id, 1, &id).await;
    let (_, back) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/shelf"),
        Some(json!({ "location_id": shelf["id"] })),
    )
    .await;
    assert_eq!(back["location_id"], shelf["id"]);

    // A spool whose location is a printer's (from before the shelf) goes
    // to the Shelf.
    let (_, at_printer) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "P1S AMS", "kind": "ams_slot" })),
    )
    .await;
    let at: uuid::Uuid = at_printer["id"].as_str().unwrap().parse().unwrap();
    let sid: uuid::Uuid = id.parse().unwrap();
    pool.run(
        rollcall::db::q("UPDATE spools SET location_id = $1 WHERE id = $2")
            .bind(at)
            .bind(sid),
    )
    .await
    .unwrap();
    put_in_printer(&app, &printer_id, 1, &id).await;
    let (_, back) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/shelf"),
        Some(json!({})),
    )
    .await;
    assert_eq!(back["location_id"], shelf["id"], "{back}");
}

#[tokio::test]
async fn a_print_waits_for_a_spool_on_the_shelf_to_go_in_the_printer() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X2D", "is_default": true })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red["filament_id"] })),
    )
    .await;

    // On the shelf: the print waits for a spool, and nothing comes off.
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "25")]);
    let (status, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["slots"][0]["status"], "pending", "{print}");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"], 900.0);

    // In the printer, the next print comes off it.
    put_in_printer(&app, &printer_id, 0, &red_id).await;
    let (_, print) = post_gcode(&app, "Gear-2.gcode", &gcode).await;
    assert_eq!(print["slots"][0]["status"], "logged", "{print}");
    assert_eq!(print["slots"][0]["spool_id"], red_id.as_str());
}

#[tokio::test]
async fn entries_of_several_left_in_a_printer_are_split_once() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P3C" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Ivory White", "#fffff0", 2000.0);
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    body["status"] = json!("sealed");
    let (_, group) = call(&app, Method::POST, "/spools", Some(body)).await;
    let group_id = group["id"].as_str().unwrap().to_string();
    // As an older Rollcall left it: the whole entry in a slot.
    pool.run(
        rollcall::db::q(
            "INSERT INTO printer_slots (printer_id, slot, spool_id) VALUES ($1, 0, $2)",
        )
        .bind(uuid::Uuid::parse_str(&printer_id).unwrap())
        .bind(uuid::Uuid::parse_str(&group_id).unwrap()),
    )
    .await
    .unwrap();

    assert_eq!(rollcall::repo::spools::tidy(&pool).await.unwrap(), 1);
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{group_id}"), None).await;
    assert_eq!(rest["spool_count"], 1);
    assert_eq!(rest["in_printers"], json!([]));
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    let items = list["items"]
        .as_array()
        .or(list.as_array())
        .unwrap()
        .clone();
    let slotted: Vec<_> = items
        .iter()
        .filter(|s| s["in_printers"].as_array().is_some_and(|a| !a.is_empty()))
        .collect();
    assert_eq!(slotted.len(), 1);
    assert_eq!(slotted[0]["spool_count"], 1);
    assert_eq!(slotted[0]["status"], "active");
    // Once: nothing left to do the second time.
    assert_eq!(rollcall::repo::spools::tidy(&pool).await.unwrap(), 0);
}

/// A printer Rollcall isn't connected to keeps the filament slots it's given
/// (an AMS's 4), and lists the spools loaded in them by name.
#[tokio::test]
async fn a_printer_has_filament_slots_and_lists_what_is_loaded() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (status, e) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P1S", "filament_slots": 40 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P1S", "filament_slots": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    assert_eq!(printer["filament_slots"], 4);
    let id = printer["id"].as_str().unwrap().to_string();

    let mut put = Vec::new();
    for (slot, (color, hex)) in [("Jade White", "#f0f0e8"), ("Marine Blue", "#1f4e8c")]
        .into_iter()
        .enumerate()
    {
        let (_, spool) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, hex, 1000.0)),
        )
        .await;
        let spool_id = spool["id"].as_str().unwrap().to_string();
        put_in_printer(&app, &id, slot as i64, &spool_id).await;
        put.push(spool_id);
    }
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let loaded = &list[0]["loaded"];
    assert_eq!(loaded.as_array().unwrap().len(), 2, "{list}");
    assert_eq!(loaded[0]["slot"], 0);
    assert_eq!(loaded[0]["spool_id"], put[0].as_str());
    assert!(
        loaded[0]["name"].as_str().unwrap().ends_with("Jade White"),
        "{loaded}"
    );
    assert_eq!(loaded[1]["color_hex"], "#1F4E8C");

    // Saved without it, it goes back to one slot for each tool.
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({ "name": "P1S" })),
    )
    .await;
    assert_eq!(p["filament_slots"], Value::Null);
}

/// A spool in a printer slot is at that printer, not at its location: a
/// search finds it by the printer's name, the location filter leaves it
/// out, and the printer filter finds it.
#[tokio::test]
async fn a_loaded_spool_is_at_its_printer() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, shelf) = call(&app, Method::POST, "/locations/shelf", None).await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut ids = Vec::new();
    for color in ["Ivory White", "Jade Green"] {
        let mut body = new_spool(color, "#00aa55", 1000.0);
        body["location_id"] = shelf["id"].clone();
        let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{spool}");
        ids.push(spool["id"].as_str().unwrap().to_string());
    }
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron 2.4" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    put_in_printer(&app, &printer_id, 0, &ids[1]).await;

    let colors = |list: &Value| -> Vec<String> {
        let mut v: Vec<String> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["color_name"].as_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    let (status, list) = call(&app, Method::GET, "/spools?q=voron", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(colors(&list), ["Jade Green"]);
    let (_, list) = call(&app, Method::GET, "/spools?q=jade%20voron", None).await;
    assert_eq!(colors(&list), ["Jade Green"]);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={shelf_id}"),
        None,
    )
    .await;
    assert_eq!(colors(&list), ["Ivory White"]);
    let (status, list) = call(
        &app,
        Method::GET,
        &format!("/spools?printer_id={printer_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(colors(&list), ["Jade Green"]);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={shelf_id}&printer_id={printer_id}"),
        None,
    )
    .await;
    // Each list keeps what matches any of its values; the two together keep
    // what is in either place.
    assert_eq!(colors(&list), ["Ivory White", "Jade Green"]);

    // The shelf counts only the spool still on it, as its filter shows.
    let (_, locations) = call(&app, Method::GET, "/locations", None).await;
    let here = locations
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == shelf["id"])
        .unwrap();
    assert_eq!(here["spools_here"], 1, "{here}");
}
