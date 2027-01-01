//! Prints: from the slicer, logged by hand, their slots, and what happens when requests race.

use super::*;

/// Slices wait until they're printed, and slicing again replaces them.
#[tokio::test]
async fn slices_wait_until_printed() {
    let pool = test_db().await;
    let app = signed_in(state(pool.clone())).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let start = spool["remaining_weight_g"].as_f64().unwrap();
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({"name": "Generic PLA", "filament_id": filament_id})),
    )
    .await;
    assert!(status.is_success());
    let weight = || async {
        let (_, s) = call(&app, Method::GET, &format!("/spools/{spool_id}"), None).await;
        s["remaining_weight_g"].as_f64().unwrap()
    };

    // A slice takes nothing yet, and isn't a print that needs a spool.
    let (status, first) = post_slice(&app, "Dragon", &orca_gcode(&[("Generic PLA", "40")])).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["awaiting_print"], true);
    assert_eq!(first["slots"][0]["status"], "pending");
    assert_eq!(weight().await, start);
    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending, json!([]));
    let (_, stats) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(stats["totals"]["pending_prints"], 0, "{stats}");

    // Slicing it again with other settings replaces it; another model doesn't.
    let (_, second) = post_slice(&app, "dragon", &orca_gcode(&[("Generic PLA", "55")])).await;
    assert_eq!(second["awaiting_print"], true);
    post_slice(&app, "Vase", &orca_gcode(&[("Generic PLA", "12")])).await;
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Vase", "dragon"], "{list}");
    assert_eq!(weight().await, start);

    // Printed: its grams come off the spool its preset is known to be.
    let id = second["id"].as_str().unwrap();
    let (status, done) = call(&app, Method::POST, &format!("/prints/{id}/printed"), None).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["awaiting_print"], false);
    assert_eq!(done["slots"][0]["status"], "logged", "{done}");
    assert_eq!(done["slots"][0]["spool_id"], spool_id.as_str());
    assert_eq!(weight().await, start - 55.0);
    // When it was sliced stays; when it was printed is kept beside it.
    assert_eq!(second["finished_at"], Value::Null, "{second}");
    assert_eq!(done["created_at"], second["created_at"], "{done}");
    assert!(done["finished_at"].is_string(), "{done}");
    assert!(
        done["finished_at"].as_str().unwrap() >= done["created_at"].as_str().unwrap(),
        "{done}"
    );
    // Nothing measured how long it ran, so there is no start to show.
    assert_eq!(done["started_at"], Value::Null, "{done}");
    // Only once.
    let (status, _) = call(&app, Method::POST, &format!("/prints/{id}/printed"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    // A new slice of a printed model doesn't replace the print.
    post_slice(&app, "Dragon", &orca_gcode(&[("Generic PLA", "60")])).await;
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);

    // `printed=true` takes it straight away, as before.
    let (_, now) = post_gcode(&app, "Bracket", &orca_gcode(&[("Generic PLA", "8")])).await;
    assert_eq!(now["awaiting_print"], false);
    assert_eq!(weight().await, start - 63.0);

    // A slice never printed goes after a week.
    pool.run(
        rollcall::db::q("UPDATE prints SET created_at = $1 WHERE name = 'Vase'")
            .bind(rollcall::db::now() - chrono::Duration::days(8)),
    )
    .await
    .unwrap();
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Bracket", "Dragon", "dragon"], "{list}");
}

/// A one-filament Bambu Studio G-code with this preset and color.
fn preset_gcode(preset: &str, color: &str, grams: &str) -> String {
    format!(
        "; HEADER_BLOCK_START\n; BambuStudio 02.03.00.70\n; HEADER_BLOCK_END\n\
         ; CONFIG_BLOCK_START\n; filament_settings_id = \"{preset}\"\n; filament_type = PLA\n\
         ; filament_colour = {color}\n; printer_settings_id = \"Bambu Lab X2D 0.4 nozzle\"\n\
         ; CONFIG_BLOCK_END\n; filament used [g] = {grams}\n"
    )
}

#[tokio::test]
async fn one_slicer_preset_in_many_colors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, green) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Bambu Green", "#00AE42", 900.0)),
    )
    .await;
    let (_, black) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 900.0)),
    )
    .await;
    let green_id = green["id"].as_str().unwrap().to_string();
    let black_id = black["id"].as_str().unwrap().to_string();
    let preset = "Bambu PLA Basic @BBL X2D 0.4 nozzle";
    let mut n = 0;
    let mut print = |color: &'static str| {
        n += 1;
        let app = app.clone();
        let name = format!("Part{n}.gcode");
        async move {
            let (status, p) = post_gcode(&app, &name, &preset_gcode(preset, color, "10")).await;
            assert_eq!(status, StatusCode::CREATED, "{p}");
            p
        }
    };
    let pick = |p: &Value, spool: &str| {
        let app = app.clone();
        let url = format!("/prints/{}/slots/1", p["id"].as_str().unwrap());
        let body = json!({ "spool_id": spool, "remember": true });
        async move {
            let (status, p) = call(&app, Method::PUT, &url, Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{p}");
        }
    };

    // Green first: picked once, remembered in green.
    let p = print("#00AE42").await;
    assert_eq!(p["slots"][0]["status"], "pending");
    pick(&p, &green_id).await;

    // The same preset in black isn't taken from the green spool.
    let p = print("#000000").await;
    assert_eq!(p["slots"][0]["status"], "pending");
    pick(&p, &black_id).await;

    // From then on, each color goes to its own spool by itself.
    let p = print("#00AE42").await;
    assert_eq!(p["slots"][0]["status"], "logged");
    assert_eq!(p["slots"][0]["spool_id"], green_id.as_str());
    let p = print("#000000").await;
    assert_eq!(p["slots"][0]["status"], "logged");
    assert_eq!(p["slots"][0]["spool_id"], black_id.as_str());
    // A color it hasn't seen waits.
    let p = print("#FFFFFF").await;
    assert_eq!(p["slots"][0]["status"], "pending");

    let (_, list) = call(&app, Method::GET, "/slicer-profiles", None).await;
    let colors: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["color_hex"].as_str().unwrap())
        .collect();
    assert_eq!(colors, ["#000000", "#00AE42"]);

    // A preset exported from Rollcall is for any color, but only takes from
    // a spool of the print's color.
    let filament = green["filament_id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Rollcall Green", "filament_id": filament })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, p) = post_gcode(
        &app,
        "Other1.gcode",
        &preset_gcode("Rollcall Green", "#00AE42", "5"),
    )
    .await;
    assert_eq!(p["slots"][0]["spool_id"], green_id.as_str());
    let (_, p) = post_gcode(
        &app,
        "Other2.gcode",
        &preset_gcode("Rollcall Green", "#000000", "5"),
    )
    .await;
    assert_eq!(p["slots"][0]["status"], "pending");

    // A profile for every color of a product is saved once for each, and a
    // print takes from the spool in its own.
    let save = |color: &str, spool: &Value| {
        let body = json!({
            "name": "X PLA @P3C",
            "color_hex": color,
            "filament_id": spool["filament_id"],
        });
        let app = app.clone();
        async move { call(&app, Method::PUT, "/slicer-profiles", Some(body)).await }
    };
    let (status, saved) = save("#00ae42", &green).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["color_hex"], "#00AE42");
    assert_eq!(save("#000000", &black).await.0, StatusCode::OK);
    for (file, color, id) in [
        ("Every1.gcode", "#00AE42", &green_id),
        ("Every2.gcode", "#000000", &black_id),
    ] {
        let (_, p) = post_gcode(&app, file, &preset_gcode("X PLA @P3C", color, "5")).await;
        assert_eq!(p["slots"][0]["spool_id"], id.as_str(), "{p}");
    }
    for wrong in ["green", "a€€"] {
        let (status, _) = save(wrong, &green).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    }
}

/// A print's pieces on the plate are set by hand, cleared with null, kept
/// when left out, and must be 1 to 100000.
#[tokio::test]
async fn a_prints_pieces_are_set_and_cleared() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 900.0)),
    )
    .await;
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Plate", "filaments": [{ "spool_id": spool["id"], "grams": 10 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["pieces"], Value::Null);
    assert_eq!(print["objects_skipped"], 0);
    assert_eq!(print["skipped_grams"], Value::Null);
    let url = format!("/prints/{}", print["id"].as_str().unwrap());
    let put = |body: Value| {
        let (app, url) = (app.clone(), url.clone());
        async move { call(&app, Method::PUT, &url, Some(body)).await }
    };
    let (status, p) = put(json!({ "project_id": null, "outcome": "success", "pieces": 28 })).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["pieces"], 28);
    let (_, p) = put(json!({ "project_id": null, "outcome": "success" })).await;
    assert_eq!(p["pieces"], 28, "left out, it stays");
    for bad in [0, -1, 100_001] {
        let (status, _) =
            put(json!({ "project_id": null, "outcome": "success", "pieces": bad })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (status, p) =
        put(json!({ "project_id": null, "outcome": "success", "pieces": null })).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["pieces"], Value::Null);
}

#[tokio::test]
async fn prints_logged_by_hand() {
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
    let weight = format!("/spools/{id}/weight");

    // Log print on a spool's card shows on the prints page.
    let (status, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -42.57, "print_name": "Bracket" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    // Two decimals, as slicers show them.
    assert_eq!(change["spool"]["remaining_weight_g"], 757.43);
    assert_eq!(change["event"]["delta_g"], -42.57);
    assert_eq!(change["event"]["kind"], "print");
    assert_eq!(change["event"]["print_name"], "Bracket");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "Bracket");
    assert_eq!(list[0]["slots"][0]["status"], "logged");
    assert_eq!(list[0]["slots"][0]["spool_id"], id.as_str());
    assert_eq!(list[0]["slots"][0]["grams"], 42.57);

    // Undoing its event gives the filament back and removes the print.
    let event = change["event"]["id"].as_i64().unwrap();
    let (status, undone) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": 42.57, "undoes": event })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["spool"]["remaining_weight_g"], 800.0);
    assert_eq!(undone["event"]["kind"], "correction");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);

    // Without a name it is still listed; deleting it there gives the grams back.
    let (_, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -10 })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 790.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list[0]["name"], "Untitled print");
    let print = list[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print}"), None).await;
    assert!(status.is_success());
    let (_, after) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // A correction that undoes something else is a plain correction.
    let (status, plain) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": -5, "undoes": 999_999 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{plain}");
    assert_eq!(plain["spool"]["remaining_weight_g"], 795.0);
}

#[tokio::test]
async fn a_spool_is_not_used_up_without_a_word() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 40.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{id}/weight");
    let left = || {
        let (app, id) = (app.clone(), id.clone());
        async move {
            let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
            (
                s["remaining_weight_g"].as_f64().unwrap(),
                s["status"].clone(),
            )
        }
    };

    // More than the spool ever held is a slip of the finger, whoever asks.
    for body in [
        json!({ "kind": "print", "delta_g": -99999 }),
        json!({ "kind": "print", "delta_g": -99999, "allow_empty": true }),
        json!({ "kind": "quick_adjust", "delta_g": -1100.5 }),
        json!({ "kind": "correction", "delta_g": -5000 }),
        json!({ "kind": "weigh_in", "gross_reading_g": -1 }),
    ] {
        let (status, refused) = call(&app, Method::POST, &weight, Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {refused}");
    }
    assert_eq!(left().await, (40.0, json!("sealed")));
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints.as_array().unwrap().len(), 0);

    // Asked to say first: more than is left is refused, with what is left.
    for body in [
        json!({ "kind": "print", "delta_g": -50, "allow_empty": false }),
        json!({ "kind": "quick_adjust", "delta_g": -40.01, "allow_empty": false }),
        // 250 g is the empty spool: at or under it there is nothing on it.
        json!({ "kind": "weigh_in", "gross_reading_g": 250, "allow_empty": false }),
        json!({ "kind": "weigh_in", "gross_reading_g": 100, "allow_empty": false }),
    ] {
        let (status, refused) = call(&app, Method::POST, &weight, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused}");
        assert_eq!(refused["error"]["code"], "would_empty", "{refused}");
        assert_eq!(refused["remaining_g"], 40.0);
    }
    assert_eq!(left().await, (40.0, json!("sealed")));
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(
        prints.as_array().unwrap().len(),
        0,
        "a refused print leaves none"
    );
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history.as_array().unwrap().len(), 1);

    // Within what is left needs no asking, down to the last gram.
    let (status, ok) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -10, "allow_empty": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["spool"]["remaining_weight_g"], 30.0);
    let (status, ok) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 275, "allow_empty": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["spool"]["remaining_weight_g"], 25.0);

    // "Yes, take the rest": the spool is used up, and the print says what
    // was asked for.
    let (status, done) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -60, "print_name": "Last one", "allow_empty": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["remaining_weight_g"], 0.0);
    assert_eq!(done["spool"]["status"], "empty");
    assert_eq!(done["event"]["delta_g"], -25.0);

    // A script, a scale or an older app says nothing either way, and gets
    // what it always did: what is there.
    let (_, other) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 40.0)),
    )
    .await;
    let other = format!("/spools/{}/weight", other["id"].as_str().unwrap());
    let (status, done) = call(
        &app,
        Method::POST,
        &other,
        Some(json!({ "kind": "quick_adjust", "delta_g": -50 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["status"], "empty");
    let (status, done) = call(
        &app,
        Method::POST,
        &other,
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["remaining_weight_g"], 0.0);
}

#[tokio::test]
async fn prints_get_more_filaments_by_hand() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let gcode = orca_gcode(&[("Generic PETG @System", "5")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();

    // A second filament the slicer didn't report waits for its grams.
    let (status, p) = call(&app, Method::POST, &format!("/prints/{id}/slots"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let slots = p["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1]["slot"], 2);
    assert_eq!(slots[1]["status"], "pending");
    assert!(slots[1]["grams"].is_null());

    // Grams and a spool log it like any other.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": red_id, "grams": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"][1]["status"], "logged");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64().unwrap(), 880.0);

    // A logged filament stays until it's undone; a waiting one can go.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/2"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, p) = call(&app, Method::POST, &format!("/prints/{id}/slots"), None).await;
    assert_eq!(p["slots"][2]["slot"], 3);
    let (status, p) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/3"), None).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"].as_array().unwrap().len(), 2);

    // A print keeps at least one filament.
    let (_, p) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/2/undo"),
        None,
    )
    .await;
    assert_eq!(p["slots"][1]["status"], "pending");
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/2"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/1"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn several_filaments_logged_by_hand_as_one_print() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (color, hex, left) in [("Red", "#ff0000", 800.0), ("Blue", "#0000ff", 30.0)] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, hex, left)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (red, blue) = (ids[0].clone(), ids[1].clone());
    let left = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1["remaining_weight_g"]
                .as_f64()
                .unwrap()
        }
    };

    // Two colors, one print, each from its own spool.
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "name": " Two-tone vase ",
            "filaments": [
                { "spool_id": red, "grams": 120.456 },
                { "spool_id": blue, "grams": 12 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Two-tone vase");
    let slots = print["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["status"], "logged");
    assert_eq!(slots[0]["spool_id"], red.as_str());
    assert_eq!(slots[0]["grams"], 120.46);
    assert_eq!(slots[0]["filament_type"], "PETG");
    assert_eq!(slots[1]["spool_id"], blue.as_str());
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let print_id = print["id"].as_str().unwrap().to_string();

    // All or nothing: asked to say first, a spool that holds too little
    // stops the whole print, and names itself.
    let (status, refused) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "filaments": [
                { "spool_id": red, "grams": 50 },
                { "spool_id": blue, "grams": 40 }
            ],
            "allow_empty": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["code"], "would_empty");
    assert_eq!(refused["spool_id"], blue.as_str());
    assert_eq!(refused["remaining_g"], 18.0);
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // What can't be a print: none, nothing, one spool twice, a spool that
    // isn't there, or more than a spool ever held. None leaves a trace.
    let gone = uuid::Uuid::new_v4().to_string();
    for (filaments, expect) in [
        (json!([]), StatusCode::BAD_REQUEST),
        (
            json!([{ "spool_id": red, "grams": 0 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": -5 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": 5 }, { "spool_id": red, "grams": 5 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": 5 }, { "spool_id": gone, "grams": 5 }]),
            StatusCode::NOT_FOUND,
        ),
        (
            json!([{ "spool_id": blue, "grams": 5 }, { "spool_id": red, "grams": 99999 }]),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "filaments": filaments })),
        )
        .await;
        assert_eq!(status, expect, "{filaments}: {body}");
    }
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Said yes to (or not asked, as before): it takes what is there.
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "filaments": [{ "spool_id": blue, "grams": 40 }],
            "allow_empty": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Untitled print");
    let (_, after) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(after["remaining_weight_g"], 0.0);
    assert_eq!(after["status"], "empty");

    // Undoing one filament of several from its spool's history gives that
    // one back and leaves the print, with the filament waiting.
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{red}/weight-events"),
        None,
    )
    .await;
    let event = history[0]["id"].as_i64().unwrap();
    assert_eq!(history[0]["print_name"], "Two-tone vase");
    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/spools/{red}/weight"),
        Some(json!({ "kind": "correction", "delta_g": 120.46, "undoes": event })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["spool"]["remaining_weight_g"], 800.0);
    let (status, print) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{print}");
    assert_eq!(print["slots"][0]["status"], "pending");
    assert_eq!(print["slots"][1]["status"], "logged");
    // Deleting the print gives back the rest.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print_id}"), None).await;
    assert!(status.is_success());
    assert_eq!(left(red).await, 800.0);
}

/// Sends these requests at the same moment, each from its own task.
pub(crate) async fn at_once(
    app: &Router,
    requests: Vec<(Method, String, Option<Value>)>,
) -> Vec<StatusCode> {
    let start = Arc::new(tokio::sync::Barrier::new(requests.len()));
    let tasks: Vec<_> = requests
        .into_iter()
        .map(|(method, uri, body)| {
            let (app, start) = (app.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                call(&app, method, &uri, body).await
            })
        })
        .collect();
    let mut statuses = Vec::new();
    for t in tasks {
        let (status, body) = t.await.unwrap();
        // The one that loses is told so plainly: never a server error.
        assert!(
            status == StatusCode::OK || status == StatusCode::CONFLICT,
            "{status}: {body}"
        );
        statuses.push(status);
    }
    statuses
}

/// Several requests for one print slot at the same moment (two tabs, an
/// assistant and the page, a retry) take its filament once and give it back
/// once. Runs on several threads so the requests really overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_print_slot_is_logged_and_undone_once() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (color, hex) in [("Red", "#ff0000"), ("Blue", "#0000ff")] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, hex, 900.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    // What both spools hold, and their weight events of one kind.
    let state = |kind: &'static str| {
        let (app, ids) = (app.clone(), ids.clone());
        async move {
            let (mut grams, mut events) = (0.0, Vec::new());
            for id in &ids {
                let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
                grams += s["remaining_weight_g"].as_f64().unwrap();
                let uri = format!("/spools/{id}/weight-events?limit=500");
                let (_, list) = call(&app, Method::GET, &uri, None).await;
                events.extend(
                    list.as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| e["kind"] == kind)
                        .cloned(),
                );
            }
            (grams, events)
        }
    };

    let gcode = orca_gcode(&[("Generic PETG @System", "10")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let print = print["id"].as_str().unwrap().to_string();
    let slot = format!("/prints/{print}/slots/1");

    // A few rounds, to give a race more than one chance to show.
    for round in 1..=3 {
        // Assigned from everywhere at once, to either spool: one wins.
        let assigns = (0..AT_ONCE)
            .map(|i| {
                let body = json!({ "spool_id": ids[i % 2], "remember": false });
                (Method::PUT, slot.clone(), Some(body))
            })
            .collect();
        let statuses = at_once(&app, assigns).await;
        let won = statuses.iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(won, 1, "{statuses:?}");
        let (grams, prints) = state("print").await;
        assert_eq!(grams, 1790.0, "round {round}");
        assert_eq!(prints.len(), round, "{prints:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(p["slots"][0]["status"], "logged", "{p}");
        // The slot points at the one event that took its grams.
        let event = prints
            .iter()
            .find(|e| e["id"] == p["slots"][0]["weight_event_id"])
            .unwrap_or_else(|| panic!("{p} {prints:?}"));
        assert_eq!(event["delta_g"], -10.0);
        assert_eq!(event["spool_id"], p["slots"][0]["spool_id"]);

        // A slot that's taken stays as it is: no skipping, new grams or
        // removing it from under its spool.
        for body in [json!({ "skip": true }), json!({ "grams": 500 })] {
            let (status, _) = call(&app, Method::PUT, &slot, Some(body)).await;
            assert_eq!(status, StatusCode::CONFLICT);
        }

        // Undone from everywhere at once: the grams come back once. An undo
        // that arrives after the others finds nothing left to do.
        let undos = (0..AT_ONCE)
            .map(|_| (Method::POST, format!("{slot}/undo"), None))
            .collect();
        let statuses = at_once(&app, undos).await;
        assert!(statuses.contains(&StatusCode::OK), "{statuses:?}");
        let (grams, corrections) = state("correction").await;
        assert_eq!(grams, 1800.0, "round {round}");
        assert_eq!(corrections.len(), round, "{corrections:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(p["slots"][0]["status"], "pending", "{p}");
        assert!(p["slots"][0]["spool_id"].is_null());
    }

    // The same for a print logged on a spool's card and undone from there:
    // the second undo of its event isn't taken for a plain correction.
    let weight = format!("/spools/{}/weight", ids[0]);
    let (status, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -25, "print_name": "Clip" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    let undo = json!({ "kind": "correction", "delta_g": 25, "undoes": change["event"]["id"] });
    let undos = (0..AT_ONCE)
        .map(|_| (Method::POST, weight.clone(), Some(undo.clone())))
        .collect();
    let statuses = at_once(&app, undos).await;
    let won = statuses.iter().filter(|s| **s == StatusCode::OK).count();
    assert_eq!(won, 1, "{statuses:?}");
    let (status, again) = call(&app, Method::POST, &weight, Some(undo)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    let (grams, corrections) = state("correction").await;
    assert_eq!(grams, 1800.0);
    assert_eq!(corrections.len(), 4, "{corrections:?}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert!(list.as_array().unwrap().iter().all(|p| p["name"] != "Clip"));

    // A print that took nothing, from a spool that was already empty, can
    // still be undone and deleted.
    let (_, empty) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "#808080", 0.0)),
    )
    .await;
    let empty = empty["id"].as_str().unwrap().to_string();
    let (status, p) = call(
        &app,
        Method::PUT,
        &slot,
        Some(json!({ "spool_id": empty, "remember": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, s) = call(&app, Method::GET, &format!("/spools/{empty}"), None).await;
    assert_eq!(s["remaining_weight_g"], 0.0);
}

/// The same G-code arriving several times at the same moment (a slicer
/// running its script twice, a retry racing the first try) is one print,
/// and its filament is taken once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_upload_at_once_is_one_print() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let mut body = new_spool("Red", "#ff0000", 900.0);
    body["status"] = json!("active");
    let (_, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red["filament_id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "25")]);
    let start = Arc::new(tokio::sync::Barrier::new(AT_ONCE));
    let tasks: Vec<_> = (0..AT_ONCE)
        .map(|_| {
            let (app, start, gcode) = (app.clone(), start.clone(), gcode.clone());
            tokio::spawn(async move {
                start.wait().await;
                post_gcode(&app, "Clip.gcode", &gcode).await
            })
        })
        .collect();
    let mut ids = std::collections::HashSet::new();
    let mut created = 0;
    for t in tasks {
        let (status, print) = t.await.unwrap();
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status}: {print}"
        );
        created += usize::from(status == StatusCode::CREATED);
        ids.insert(print["id"].as_str().unwrap().to_string());
    }
    assert_eq!(created, 1);
    assert_eq!(ids.len(), 1, "{ids:?}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let (_, s) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(s["remaining_weight_g"], 875.0, "{s}");
}

#[tokio::test]
async fn prints_from_the_slicer() {
    let pool = test_db().await;
    let app = app(pool).await;
    let weight = |s: &Value| s["remaining_weight_g"].as_f64().unwrap();
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let (_, blue) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 500.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let blue_id = blue["id"].as_str().unwrap().to_string();
    let red_filament = red["filament_id"].as_str().unwrap().to_string();
    let spool = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1
        }
    };

    // Exporting a preset from Rollcall records which filament it is.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red_filament })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A known preset is logged by itself; an unknown one waits for a spool.
    let gcode = orca_gcode(&[
        ("Red PETG (Rollcall)", "12.34"),
        ("Generic PETG @System", "1.26"),
    ]);
    let (status, print) = post_gcode(&app, "Benchy_PETG.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Benchy_PETG");
    assert_eq!(print["slicer"], "OrcaSlicer 2.3.1");
    assert_eq!(print["printer_preset"], "X1C 0.4");
    let id = print["id"].as_str().unwrap().to_string();
    let slots = print["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["status"], "logged");
    assert_eq!(slots[0]["spool_id"], red_id.as_str());
    assert_eq!(slots[0]["spool"]["color_name"], "Red");
    assert_eq!(slots[0]["profile_filament_id"], red_filament.as_str());
    assert_eq!(slots[1]["status"], "pending");
    assert_eq!(slots[1]["color_hex"], "#0000FF");
    let red_now = spool(red_id.clone()).await;
    assert_eq!(weight(&red_now), 887.66);
    assert_eq!(red_now["status"], "active");

    // The same upload again (a slicer can run its scripts twice) isn't logged twice.
    let (status, again) = post_gcode(&app, "Benchy_PETG.gcode", &gcode).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["id"], id.as_str());
    assert_eq!(weight(&spool(red_id.clone()).await), 887.66);

    // A whole file, moves and all, is read in passing: megabytes of G-code
    // around the same few lines log the same print.
    let moves = "G1 X10.123 Y20.456 E0.0312 F1800\n".repeat(200_000);
    let whole = format!("{moves}{gcode}{moves}");
    assert!(whole.len() > 12 * 1024 * 1024);
    let (status, big) = post_gcode(&app, "Benchy_PETG.gcode", &whole).await;
    assert_eq!(status, StatusCode::OK, "{big}");
    assert_eq!(big["id"], id.as_str());
    // A file made to fill memory doesn't: settings lines without end are
    // turned away with a plain answer, and one line that never ends is
    // passed over, which leaves a file that says nothing of a print.
    let endless = format!("; filament_settings_id = \"{}\"\n", "x".repeat(1000)).repeat(5000);
    let (status, refused) = post_gcode(&app, "Bomb.gcode", &endless).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(refused["error"]["code"], "payload_too_large", "{refused}");
    let one_line = format!("; filament_type = {}", "PLA;".repeat(600_000));
    let (status, refused) = post_gcode(&app, "Bomb.gcode", &one_line).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 1);

    // Picking the spool logs it and remembers the preset.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": blue_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"][1]["status"], "logged");
    assert_eq!(weight(&spool(blue_id.clone()).await), 498.74);
    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 0);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": blue_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, profiles) = call(&app, Method::GET, "/slicer-profiles", None).await;
    assert_eq!(profiles.as_array().unwrap().len(), 2);

    // Undo gives the filament back; skip and bad requests.
    let (status, p) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(p["slots"][0]["status"], "pending");
    assert_eq!(weight(&spool(red_id.clone()).await), 900.0);
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "skip": true })),
    )
    .await;
    assert_eq!(p["slots"][0]["status"], "skipped");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/9"),
        Some(json!({ "skip": true })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The next print with the remembered preset, in the same color, is
    // logged by itself.
    let (_, p2) = post_gcode(
        &app,
        "Cube.gcode",
        &preset_gcode("Generic PETG @System", "#0000FF", "5"),
    )
    .await;
    assert_eq!(p2["slots"][0]["status"], "logged");
    assert_eq!(weight(&spool(blue_id.clone()).await), 493.74);

    // Two open spools of the same filament: Rollcall can't tell, so it waits.
    let (_, _) = call(
        &app,
        Method::POST,
        "/spools",
        Some(json!({ "filament_id": red_filament, "initial_weight_g": 1000, "status": "active" })),
    )
    .await;
    let (_, p3) = post_gcode(
        &app,
        "Vase.gcode",
        &orca_gcode(&[("Red PETG (Rollcall)", "30")]),
    )
    .await;
    assert_eq!(p3["slots"][0]["status"], "pending");

    // Deleting a print gives back what it took.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(weight(&spool(blue_id.clone()).await), 495.0);
    let (status, _) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, all) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);

    // Not slicer G-code.
    let (status, _) = post_gcode(&app, "x.gcode", "G1 X0\nG1 X1\n").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, mine) = call(
        &app,
        Method::GET,
        &format!("/slicer-profiles?filament_id={red_filament}"),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/slicer-profiles/Red%20PETG%20(Rollcall)",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn several_spools_fill_several_slots() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut three = new_spool("Red", "c00", 0.0);
    three.as_object_mut().unwrap().remove("remaining_weight_g");
    three["initial_weight_g"] = json!(3000);
    three["spool_count"] = json!(3);
    three["purchase_price"] = json!(60);
    let (_, three) = call(&app, Method::POST, "/spools", Some(three)).await;
    let three = three["id"].as_str().unwrap().to_string();
    let (_, one) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00c", 900.0)),
    )
    .await;
    let one = one["id"].as_str().unwrap().to_string();
    let mut printers = Vec::new();
    for name in ["X1C", "P1S"] {
        let (status, p) = call(
            &app,
            Method::POST,
            "/printers",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        printers.push(p["id"].as_str().unwrap().to_string());
    }
    let put = |printer: &str, slot: i32, spool: &str| {
        let app = app.clone();
        let uri = format!("/printers/{printer}/slots/{slot}");
        let body = json!({ "spool_id": spool });
        async move { call(&app, Method::PUT, &uri, Some(body)).await }
    };
    let get = |id: &str| {
        let app = app.clone();
        let uri = format!("/spools/{id}");
        async move { call(&app, Method::GET, &uri, None).await.1 }
    };

    // Picking an entry of three for a slot takes one spool out, opened, into
    // its own entry; the other two stay sealed.
    let (status, a) = put(&printers[0], 0, &three).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    let first = a[0]["spool_id"].as_str().unwrap().to_string();
    assert_ne!(first, three);
    let f = get(&first).await;
    assert_eq!(f["spool_count"], 1, "{f}");
    assert_eq!(f["status"], "active");
    assert_eq!(f["remaining_weight_g"], 1000.0);
    assert_eq!(f["purchase_price"], 20.0);
    let rest = get(&three).await;
    assert_eq!(rest["spool_count"], 2, "{rest}");
    assert_eq!(rest["initial_weight_g"], 2000.0);
    assert_eq!(rest["remaining_weight_g"], 2000.0);
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["purchase_price"], 40.0);

    // Picking the same spool for its slot again changes nothing.
    let (_, again) = put(&printers[0], 0, &first).await;
    assert_eq!(again, json!([{"slot": 0, "spool_id": first}]));

    // Another printer takes another; then the last one is a single spool.
    let (_, b) = put(&printers[1], 2, &three).await;
    let second = b[0]["spool_id"].as_str().unwrap().to_string();
    assert!(second != three && second != first);
    assert_eq!(get(&three).await["spool_count"], 1);
    let (_, a) = put(&printers[0], 1, &three).await;
    assert_eq!(
        a,
        json!([{"slot": 0, "spool_id": first}, {"slot": 1, "spool_id": three}])
    );

    // A single spool moves.
    let (_, b) = put(&printers[1], 0, &one).await;
    assert_eq!(
        b,
        json!([{"slot": 0, "spool_id": one}, {"slot": 2, "spool_id": second}])
    );
    let (_, a) = put(&printers[0], 0, &one).await;
    assert_eq!(
        a,
        json!([{"slot": 0, "spool_id": one}, {"slot": 1, "spool_id": three}])
    );
}

/// A print keeps one filament however its others are taken off: removed
/// from everywhere at once (two tabs, an assistant and the page), all but
/// one go, and the request that would take the last one is refused. Runs
/// on several threads so the requests really overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_print_keeps_one_filament_when_removals_race() {
    const FILAMENTS: usize = 4;
    let pool = test_db().await;
    let app = app(pool).await;
    let gcode = orca_gcode(&[("Generic PETG @System", "10")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let print = print["id"].as_str().unwrap().to_string();
    let slots_of = |p: &Value| -> Vec<i64> {
        p["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["slot"].as_i64().unwrap())
            .collect()
    };

    // A few rounds, to give a race more than one chance to show.
    for round in 1..=3 {
        let mut p = Value::Null;
        for _ in 1..FILAMENTS {
            let (status, added) =
                call(&app, Method::POST, &format!("/prints/{print}/slots"), None).await;
            assert_eq!(status, StatusCode::CREATED, "{added}");
            p = added;
        }
        let slots = slots_of(&p);
        assert_eq!(slots.len(), FILAMENTS, "round {round}: {p}");
        let removals = slots
            .iter()
            .map(|n| (Method::DELETE, format!("/prints/{print}/slots/{n}"), None))
            .collect();
        let statuses = at_once(&app, removals).await;
        let removed = statuses.iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(removed, FILAMENTS - 1, "round {round}: {statuses:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(slots_of(&p).len(), 1, "round {round}: {p}");
    }

    // One at a time it says why, and a filament that isn't there is not found.
    let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
    let last = slots_of(&p)[0];
    let (status, body) = call(
        &app,
        Method::DELETE,
        &format!("/prints/{print}/slots/{last}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "a print needs at least one filament"
    );
    let (status, body) = call(
        &app,
        Method::DELETE,
        &format!("/prints/{print}/slots/31"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

/// Two spools of one filament from different lots in one print are flagged,
/// with the lots; the same lot, a missing lot, other filaments, one slot, a
/// skipped slot or a deleted spool are not.
#[tokio::test]
async fn a_print_from_two_lots_of_one_filament_is_flagged() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let spool = |color: &str, lot: Option<&str>| {
        let app = app.clone();
        let mut body = new_spool(color, "#111111", 800.0);
        body["lot_number"] = json!(lot);
        async move {
            let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{s}");
            (
                s["id"].as_str().unwrap().to_string(),
                s["filament_id"].as_str().unwrap().to_string(),
            )
        }
    };
    let print = |spools: Vec<String>| {
        let app = app.clone();
        let filaments: Vec<Value> = spools
            .iter()
            .map(|id| json!({ "spool_id": id, "grams": 10 }))
            .collect();
        async move {
            let (status, p) = call(
                &app,
                Method::POST,
                "/prints/by-hand",
                Some(json!({ "filaments": filaments })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{p}");
            let id = p["id"].as_str().unwrap().to_string();
            // The list and the print itself say the same.
            let (_, one) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            let (_, list) = call(&app, Method::GET, "/prints", None).await;
            let listed = list
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["id"] == id.as_str())
                .unwrap()
                .clone();
            assert_eq!(one["mixed_lots"], listed["mixed_lots"]);
            assert_eq!(one["mixed_lot_filaments"], listed["mixed_lot_filaments"]);
            one
        }
    };

    let (a, black) = spool("Black", Some("A123")).await;
    let (b, black_too) = spool("Black", Some(" B456 ")).await;
    assert_eq!(black, black_too, "the same filament");
    let (same_lot, _) = spool("Black", Some(" a123")).await;
    let (no_lot, _) = spool("Black", None).await;
    let (red, red_filament) = spool("Red", Some("Z999")).await;
    assert_ne!(red_filament, black);

    // Different lots of one filament: flagged, with both lots.
    let p = print(vec![a.clone(), b.clone()]).await;
    assert_eq!(p["mixed_lots"], true, "{p}");
    let mixed = p["mixed_lot_filaments"].as_array().unwrap();
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0]["filament_id"], black.as_str());
    assert_eq!(mixed[0]["name"], "Bambu Lab PETG HF · Black");
    assert_eq!(mixed[0]["lots"], json!(["A123", "B456"]));
    assert_eq!(p["slots"][0]["spool"]["lot_number"], "A123");
    assert_eq!(p["slots"][0]["spool"]["filament_id"], black.as_str());

    // The same lot, written another way: not flagged.
    let p = print(vec![a.clone(), same_lot]).await;
    assert_eq!(p["mixed_lots"], false, "{p}");
    assert_eq!(p["mixed_lot_filaments"], json!([]));

    // A spool without a lot never flags.
    let p = print(vec![a.clone(), no_lot]).await;
    assert_eq!(p["mixed_lots"], false, "{p}");

    // Different filaments, whatever their lots: not flagged.
    let p = print(vec![a.clone(), red]).await;
    assert_eq!(p["mixed_lots"], false, "{p}");

    // One slot: not flagged.
    let p = print(vec![b]).await;
    assert_eq!(p["mixed_lots"], false, "{p}");
    assert_eq!(p["mixed_lot_filaments"], json!([]));

    // A skipped slot keeps its spool but took nothing from it: not flagged.
    let (c, _) = spool("Black", Some("C789")).await;
    let p = print(vec![a.clone(), c.clone()]).await;
    assert_eq!(p["mixed_lots"], true, "{p}");
    let id = p["id"].as_str().unwrap().to_string();
    pool.run(
        rollcall::db::q(
            "UPDATE print_slots SET status = 'skipped' WHERE print_id = $1 AND slot = 2",
        )
        .bind(id.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][1]["status"], "skipped", "{p}");
    assert_eq!(p["slots"][1]["spool"]["lot_number"], "C789", "{p}");
    assert_eq!(p["mixed_lots"], false, "{p}");
    assert_eq!(p["mixed_lot_filaments"], json!([]));

    // A deleted spool's lot is no longer known: only the lots left count.
    let (d, _) = spool("Black", Some("D000")).await;
    let (e, _) = spool("Black", Some("E111")).await;
    let p = print(vec![a.clone(), d.clone(), e]).await;
    assert_eq!(
        p["mixed_lot_filaments"][0]["lots"],
        json!(["A123", "D000", "E111"]),
        "{p}"
    );
    let id = p["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{d}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert!(p["slots"][1]["spool"].is_null(), "{p}");
    assert_eq!(
        p["mixed_lot_filaments"][0]["lots"],
        json!(["A123", "E111"]),
        "{p}"
    );
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{a}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["mixed_lots"], false, "{p}");
    assert_eq!(p["mixed_lot_filaments"], json!([]));
}
