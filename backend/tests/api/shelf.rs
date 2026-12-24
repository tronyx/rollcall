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

/// `no_location` keeps the spools in no location and no printer slot, and
/// with a location or a printer keeps what is in any of them.
#[tokio::test]
async fn spools_in_no_location() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, shelf) = call(&app, Method::POST, "/locations/shelf", None).await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut ids = Vec::new();
    for (color, on_shelf) in [
        ("Ivory White", true),
        ("Jade Green", false),
        ("Coal Black", false),
    ] {
        let mut body = new_spool(color, "#00aa55", 1000.0);
        if on_shelf {
            body["location_id"] = shelf["id"].clone();
        }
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
    // Loaded, with no location to go back to: at the printer, not nowhere.
    put_in_printer(&app, &printer_id, 0, &ids[2]).await;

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
    let (status, list) = call(&app, Method::GET, "/spools?no_location=true", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(colors(&list), ["Jade Green"]);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?no_location=true&location_id={shelf_id}"),
        None,
    )
    .await;
    assert_eq!(colors(&list), ["Ivory White", "Jade Green"]);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?no_location=true&printer_id={printer_id}"),
        None,
    )
    .await;
    assert_eq!(colors(&list), ["Coal Black", "Jade Green"]);
    let (_, summary) = call(&app, Method::GET, "/spools/summary?no_location=true", None).await;
    assert_eq!(summary["total"], 1, "{summary}");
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

/// A place's entry in `GET /locations`, by id.
async fn location_of(app: &Router, id: &str) -> Value {
    let (_, locations) = call(app, Method::GET, "/locations", None).await;
    locations
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == id)
        .unwrap()
        .clone()
}

/// The ids of the spools a dashboard query lists, sorted.
async fn listed(app: &Router, query: &str) -> Vec<String> {
    let (status, list) = call(app, Method::GET, &format!("/spools?{query}"), None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let mut ids: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

async fn add_place(app: &Router, body: Value) -> String {
    let (status, l) = call(app, Method::POST, "/locations", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{l}");
    l["id"].as_str().unwrap().to_string()
}

/// The account's own shelf, which every account has.
async fn the_shelf(app: &Router) -> String {
    let (status, l) = call(app, Method::POST, "/locations/shelf", None).await;
    assert_eq!(status, StatusCode::OK, "{l}");
    l["id"].as_str().unwrap().to_string()
}

async fn add_spool_at(app: &Router, color: &str, at: &str) -> String {
    let mut body = new_spool(color, "#336699", 1000.0);
    body["location_id"] = json!(at);
    let (status, s) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

async fn add_printer(app: &Router, name: &str) -> String {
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

/// A single-spool place whose spool is loaded in a printer has room, and a
/// swap there never moves the loaded spool's home: the move dialog and the
/// server count the same spools as being in the way.
#[tokio::test]
async fn a_swap_leaves_a_loaded_spool_where_it_lives() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let ams = add_place(
        &app,
        json!({ "name": "AMS A1", "kind": "ams_slot", "capacity": 1 }),
    )
    .await;
    let shelf = the_shelf(&app).await;
    let a = add_spool_at(&app, "Amber", &ams).await;
    let b = add_spool_at(&app, "Blue", &shelf).await;
    let c = add_spool_at(&app, "Cyan", &shelf).await;
    let x1c = add_printer(&app, "X1C").await;
    put_in_printer(&app, &x1c, 0, &a).await;

    let here = location_of(&app, &ams).await;
    assert_eq!(here["spools_here"], 0, "{here}");
    assert_eq!(here["spools_in_printers"], 1, "{here}");
    assert_eq!(listed(&app, &format!("location_id={ams}")).await, [""; 0]);

    // Cyan moves in: nothing is in the way.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{c}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"], json!([]));

    // Blue swaps with Cyan alone; Amber still lives in the AMS slot.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{b}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let out: Vec<&str> = moved["moved_out"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(out, [c.as_str()]);
    let (_, amber) = call(&app, Method::GET, &format!("/spools/{a}"), None).await;
    assert_eq!(amber["location_id"], ams.as_str());
}

/// An entry of several rolls with one in a slot still has the others at
/// its location: they count there, and its location's filter keeps it.
#[tokio::test]
async fn the_rest_of_an_entry_stays_at_its_location() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let shelf = the_shelf(&app).await;
    let mut body = new_spool("Ivory White", "#fffff0", 3000.0);
    body["initial_weight_g"] = json!(3000);
    body["spool_count"] = json!(3);
    body["location_id"] = json!(shelf);
    let (status, group) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{group}");
    let group = group["id"].as_str().unwrap().to_string();
    let printer = add_printer(&app, "P3C").await;
    // Loading one through the API takes it out into its own entry; a slot
    // can still hold an entry of several (one placed before that, or one
    // whose count was raised since), so this puts it there directly.
    pool.run(
        rollcall::db::q(
            "INSERT INTO printer_slots (printer_id, slot, spool_id) VALUES ($1, $2, $3)",
        )
        .bind(printer.parse::<uuid::Uuid>().unwrap())
        .bind(0_i16)
        .bind(group.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();

    let here = location_of(&app, &shelf).await;
    assert_eq!(here["spools_here"], 2, "{here}");
    assert_eq!(here["spools_in_printers"], 1, "{here}");
    assert_eq!(
        listed(&app, &format!("location_id={shelf}")).await,
        std::slice::from_ref(&group)
    );
    assert_eq!(
        listed(&app, &format!("printer_id={printer}")).await,
        [group]
    );
}

/// A spool in a box on a shelf, loaded in a printer, is in neither: not
/// under the box, nor under the shelf the box is on.
#[tokio::test]
async fn a_loaded_spool_from_a_box_inside_a_place_is_at_the_printer() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let shelf = the_shelf(&app).await;
    let dry_box = add_place(
        &app,
        json!({ "name": "Dry box", "kind": "dry_box", "parent_id": shelf }),
    )
    .await;
    let boxed = add_spool_at(&app, "Teal", &dry_box).await;
    let loose = add_spool_at(&app, "Plum", &shelf).await;
    let printer = add_printer(&app, "MK4").await;
    put_in_printer(&app, &printer, 0, &boxed).await;

    assert_eq!(listed(&app, &format!("location_id={shelf}")).await, [loose]);
    assert_eq!(
        listed(&app, &format!("location_id={dry_box}")).await,
        [""; 0]
    );
    let in_box = location_of(&app, &dry_box).await;
    assert_eq!(in_box["spools_here"], 0, "{in_box}");
    assert_eq!(in_box["spools_in_printers"], 1, "{in_box}");
    assert_eq!(
        listed(&app, &format!("printer_id={printer}")).await,
        [boxed]
    );
}

/// Only its owner's printers take a spool from its location: one loaded
/// into the printer of someone it's shared with to edit still counts, and
/// shows, at its location.
#[tokio::test]
async fn a_spool_in_someone_elses_printer_stays_at_its_location() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let shelf = the_shelf(&alice).await;
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{shelf}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let spool = add_spool_at(&alice, "Gold", &shelf).await;
    let bobs = add_printer(&bob, "Bob's Ender").await;
    put_in_printer(&bob, &bobs, 0, &spool).await;

    let here = location_of(&alice, &shelf).await;
    assert_eq!(here["spools_here"], 1, "{here}");
    assert_eq!(here["spools_in_printers"], 0, "{here}");
    assert_eq!(
        listed(&alice, &format!("location_id={shelf}")).await,
        std::slice::from_ref(&spool)
    );
    assert_eq!(
        listed(&bob, &format!("location_id={shelf}")).await,
        std::slice::from_ref(&spool)
    );
    assert_eq!(listed(&bob, &format!("printer_id={bobs}")).await, [""; 0]);
}

/// Sharing all your locations always shares your Shelf: an account whose
/// Shelf couldn't be made at start-up gets it then.
#[tokio::test]
async fn sharing_all_locations_makes_a_missing_shelf() {
    let pool = test_db().await;
    let (app, alice) = as_user(&pool, "alice").await;
    let _bob = as_user(&pool, "bob").await;
    pool.run(
        rollcall::db::q("DELETE FROM locations WHERE owner_id = $1")
            .bind(alice.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (status, shared) = call(
        &app,
        Method::PUT,
        "/locations/shares",
        Some(json!({ "username": "bob" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    assert_eq!(shared["locations"], 1);
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(all[0]["is_shelf"], true, "{all}");
}
