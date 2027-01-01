//! Filaments: what is known about them, materials, finish and colors, and the filament catalog.

use super::*;

#[tokio::test]
async fn filament_know_how() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Materials come with defaults; an admin can change them.
    let (_, materials) = call(&app, Method::GET, "/materials", None).await;
    let pla = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PLA")
        .unwrap()
        .clone();
    assert_eq!(pla["dry_after_days"], 60);
    assert_eq!(pla["default_nozzle_temp_min_c"], 190);
    let cf = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PLA-CF")
        .unwrap()
        .clone();
    assert_eq!(cf["is_abrasive"], true);
    let mut changed = pla.clone();
    changed["default_bed_temp_min_c"] = json!(55);
    changed["default_bed_temp_max_c"] = json!(60);
    changed["dry_after_days"] = json!(45);
    let (status, saved) = call(
        &app,
        Method::PUT,
        &format!("/materials/{}", pla["id"].as_str().unwrap()),
        Some(changed),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["dry_after_days"], 45);
    let mut bad = pla.clone();
    bad["default_nozzle_temp_min_c"] = json!(260);
    bad["default_nozzle_temp_max_c"] = json!(200);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/materials/{}", pla["id"].as_str().unwrap()),
        Some(bad),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A new filament starts from its material's defaults where it says nothing.
    let mut body = new_spool("White", "#ffffff", 1000.0);
    body["filament"]["material_code"] = json!("pla");
    body["status"] = json!("active");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let (_, filament) = call(
        &app,
        Method::GET,
        &format!("/filaments/{}", spool["filament_id"].as_str().unwrap()),
        None,
    )
    .await;
    // The page's nozzle range stays; the bed range and drying come from PLA.
    assert_eq!(filament["nozzle_temp_min_c"], 230);
    assert_eq!(filament["bed_temp_min_c"], 55);
    assert_eq!(filament["drying_temp_c"], 50);
    assert_eq!(filament["density_g_cm3"], 1.24);
    assert_eq!(spool["remaining_length_m"], 335.3);
    assert_eq!(spool["is_abrasive"], false);
    assert_eq!(spool["needs_drying"], false);
    assert!(spool["dry_by"].is_string(), "{spool}");

    // A sealed spool has no drying date; an abrasive filament says so.
    let mut body = new_spool("Black", "#000000", 1000.0);
    body["filament"]["material_code"] = json!("pla-cf");
    let (_, sealed) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert!(sealed["dry_by"].is_null(), "{sealed}");
    assert_eq!(sealed["is_abrasive"], true);

    // Printers can say they have a hardened nozzle.
    let (status, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "hardened_nozzle": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    assert_eq!(printer["hardened_nozzle"], true);
}

/// Materials: more of them from the start, added by being used, and an
/// admin adds, renames and removes them.
#[tokio::test]
async fn materials_are_added_renamed_and_removed() {
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let materials = |app: Router| async move {
        let (status, list) = call(&app, Method::GET, "/materials", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        list.as_array().unwrap().clone()
    };
    let named = |list: &[Value], code: &str| list.iter().find(|m| m["code"] == code).cloned();

    // The list starts with the common ones, each once.
    let list = materials(admin.clone()).await;
    let mut codes: Vec<&str> = list.iter().map(|m| m["code"].as_str().unwrap()).collect();
    for code in [
        "PLA", "PETG", "PCTG", "PET", "PET-CF", "PP", "PPS", "PPS-CF", "PA6-CF", "PAHT-CF", "PVB",
        "BVOH", "HIPS", "PVA", "TPE", "PC-ABS",
    ] {
        assert!(codes.contains(&code), "{code} in {codes:?}");
    }
    let count = codes.len();
    codes.sort();
    codes.dedup();
    assert_eq!(codes.len(), count, "no code twice");
    let pctg = named(&list, "PCTG").unwrap();
    assert_eq!(pctg["family"], "PETG");
    assert_eq!(pctg["density_g_cm3"], 1.23);
    assert_eq!(pctg["filament_count"], 0);
    assert_eq!(named(&list, "PPS-CF").unwrap()["is_abrasive"], true);

    // Anyone adds a material by using it. It starts from what its code
    // says: PLA's family and defaults for a kind of PLA.
    let mut wood = new_spool("Walnut", "#5c4033", 1000.0);
    wood["filament"]["material_code"] = json!("pla wood");
    wood["filament"]["nozzle_temp_min_c"] = Value::Null;
    wood["filament"]["nozzle_temp_max_c"] = Value::Null;
    let (status, spool) = call(&bob, Method::POST, "/spools", Some(wood.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["material_code"], "PLA-WOOD");
    assert_eq!(spool["finish"], "wood", "the code says so");
    let list = materials(bob.clone()).await;
    let new = named(&list, "PLA-WOOD").expect("added with the spool");
    assert_eq!(new["display_name"], "PLA-WOOD");
    assert_eq!(new["family"], "PLA");
    assert_eq!(new["density_g_cm3"], 1.24);
    assert_eq!(new["default_nozzle_temp_min_c"], 190);
    assert_eq!(new["dry_after_days"], 60);
    assert_eq!(new["is_abrasive"], false);
    assert_eq!(new["filament_count"], 1);
    // Its filament got those defaults, and the family filter finds it.
    let filament = format!("/filaments/{}", spool["filament_id"].as_str().unwrap());
    let (_, f) = call(&bob, Method::GET, &filament, None).await;
    assert_eq!(f["nozzle_temp_min_c"], 190);
    assert_eq!(f["density_g_cm3"], 1.24);
    let (_, found) = call(&bob, Method::GET, "/spools?material_family=pla", None).await;
    assert_eq!(found.as_array().unwrap().len(), 1);
    // Used again, in any spelling, it is the same material.
    wood["filament"]["color_name"] = json!("Oak");
    wood["filament"]["material_code"] = json!("PLA_Wood");
    let (status, again) = call(&admin, Method::POST, "/spools", Some(wood)).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again["material_id"], spool["material_id"]);
    assert_eq!(materials(bob.clone()).await.len(), list.len());

    // One Rollcall can't place is its own family; fibre makes it abrasive.
    let mut peek = new_spool("Natural", "#c8b89a", 500.0);
    peek["filament"]["material_code"] = json!("peek-cf");
    let (status, spool) = call(&bob, Method::POST, "/spools", Some(peek)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["is_abrasive"], true);
    let peek = named(&materials(bob.clone()).await, "PEEK-CF").unwrap();
    assert_eq!(peek["family"], "PEEK");
    assert_eq!(peek["density_g_cm3"], Value::Null);
    assert_eq!(peek["default_nozzle_temp_min_c"], Value::Null);
    // Changing a filament to a new material adds it too.
    let (_, f) = call(&bob, Method::GET, &filament, None).await;
    let mut edit = f.clone();
    edit["material_code"] = json!("pla-hemp");
    let (status, f) = call(&bob, Method::PUT, &filament, Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["material_code"], "PLA-HEMP");
    assert!(named(&materials(bob.clone()).await, "PLA-HEMP").is_some());

    // Adding one outright, renaming and removing are the admin's.
    let pekk = json!({ "code": "pekk", "display_name": "PEKK", "family": "paek", "density_g_cm3": 1.3, "default_nozzle_temp_min_c": 340, "default_nozzle_temp_max_c": 380 });
    let wood_uri = format!("/materials/{}", new["id"].as_str().unwrap());
    let (status, _) = call(&bob, Method::POST, "/materials", Some(pekk.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&bob, Method::PUT, &wood_uri, Some(new.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&bob, Method::DELETE, &wood_uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, made) = call(&admin, Method::POST, "/materials", Some(pekk.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["code"], "PEKK");
    assert_eq!(made["display_name"], "PEKK");
    assert_eq!(made["family"], "PAEK");
    assert_eq!(made["density_g_cm3"], 1.3);
    assert_eq!(made["default_nozzle_temp_max_c"], 380);
    assert_eq!(made["filament_count"], 0);
    let (status, body) = call(&admin, Method::POST, "/materials", Some(pekk)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    // With only a code, the rest comes from the code.
    let (status, asa) = call(
        &admin,
        Method::POST,
        "/materials",
        Some(json!({ "code": "ASA-GF" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{asa}");
    assert_eq!(asa["family"], "ASA");
    assert_eq!(asa["is_abrasive"], true);
    assert_eq!(asa["density_g_cm3"], 1.07);
    assert_eq!(asa["default_bed_temp_min_c"], 90);
    for bad in [
        json!({ "code": "" }),
        json!({ "code": "P.E.T" }),
        json!({ "code": "ABC", "family": "no good!" }),
        json!({ "code": "ABC", "default_nozzle_temp_min_c": 300, "default_nozzle_temp_max_c": 200 }),
    ] {
        let (status, body) = call(&admin, Method::POST, "/materials", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (status, body) = call(
        &admin,
        Method::POST,
        "/materials",
        Some(json!({ "code": "ABC", "default_nozzle_temp_min_c": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // A rename changes the name, and the code or family when they're sent.
    // Spools show the new code.
    let (_, list) = call(&admin, Method::GET, "/materials", None).await;
    let mut rename = named(list.as_array().unwrap(), "PLA-WOOD").unwrap();
    rename["display_name"] = json!("Wood PLA");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["display_name"], "Wood PLA");
    assert_eq!(saved["code"], "PLA-WOOD");
    rename["code"] = json!("pla-w");
    rename["family"] = json!("wood");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["code"], "PLA-W");
    assert_eq!(saved["family"], "WOOD");
    let (_, s) = call(
        &admin,
        Method::GET,
        &format!("/spools/{}", again["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["material_code"], "PLA-W");
    // A body from before codes could change leaves the code alone.
    let mut old = rename.clone();
    old.as_object_mut().unwrap().remove("code");
    old.as_object_mut().unwrap().remove("family");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(old)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["code"], "PLA-W");
    assert_eq!(saved["family"], "WOOD");
    rename["code"] = json!("PLA");
    let (status, body) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    rename["code"] = json!("not a code!");
    let (status, _) = call(&admin, Method::PUT, &wood_uri, Some(rename)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // One in use stays, whoever's filament it is; an unused one goes.
    let (status, body) = call(&admin, Method::DELETE, &wood_uri, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("1 filament is of it"), "{message}");
    assert!(named(&materials(admin.clone()).await, "PLA-W").is_some());
    let pekk_uri = format!("/materials/{}", made["id"].as_str().unwrap());
    let (status, _) = call(&admin, Method::DELETE, &pekk_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&admin, Method::DELETE, &pekk_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(named(&materials(admin.clone()).await, "PEKK").is_none());
    // Even one Rollcall came with, which using it again brings back.
    let hips = named(&materials(admin.clone()).await, "HIPS").unwrap();
    let hips_uri = format!("/materials/{}", hips["id"].as_str().unwrap());
    let (status, _) = call(&admin, Method::DELETE, &hips_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let mut body = new_spool("White", "#ffffff", 1000.0);
    body["filament"]["material_code"] = json!("hips");
    let (status, spool) = call(&admin, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["material_code"], "HIPS");
}

#[tokio::test]
async fn edit_filament() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();
    let uri = format!("/filaments/{filament_id}");

    let edit = json!({
        "brand_name": "polymaker",
        "material_code": "pla",
        "product_name": "PolyTerra",
        "color_name": " Charcoal Black ",
        "color_hex": "222",
        "diameter_mm": 1.75,
        "nozzle_temp_min_c": 190,
        "nozzle_temp_max_c": 220,
        "td_value": 1.2
    });
    let (status, f) = call(&app, Method::PUT, &uri, Some(edit.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["brand_name"], "Polymaker");
    assert_eq!(f["material_code"], "PLA");
    assert_eq!(f["color_name"], "Charcoal Black");
    assert_eq!(f["color_hex"], "#222222");
    assert_eq!(f["nozzle_temp_max_c"], 220);
    // Fields left out are cleared, like the spool PUT.
    assert_eq!(f["bed_temp_min_c"], Value::Null);

    // The spool shows the new details.
    let (_, s) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["brand_name"], "Polymaker");
    assert_eq!(s["color_name"], "Charcoal Black");

    // Bad input is a 400, a missing filament a 404.
    let mut bad = edit.clone();
    bad["material_code"] = json!("no pe!");
    let (status, _) = call(&app, Method::PUT, &uri, Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut bad = edit.clone();
    bad["nozzle_temp_min_c"] = json!(260);
    let (status, body) = call(&app, Method::PUT, &uri, Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // In Rollcall's words, not the database's: no table, column or
    // constraint names, and nothing of what was sent.
    assert_eq!(body["error"]["code"], "validation_failed");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.ends_with("Rollcall accepts."), "{message}");
    for raw in [
        "filaments",
        "nozzle_temp",
        "_ck",
        "constraint",
        "CHECK",
        "260",
    ] {
        assert!(!message.contains(raw), "{message}");
    }

    // The product link is shown as a link, so it has to be a web address.
    for link in [
        "javascript:alert(1)",
        "data:text/html,x",
        "example.com/pla",
        "https://",
    ] {
        let mut bad = edit.clone();
        bad["source_url"] = json!(link);
        let (status, body) = call(&app, Method::PUT, &uri, Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{link}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("http://"),
            "{body}"
        );
        let mut new = new_spool("Pink", "#ff00ff", 500.0);
        new["filament"]["source_url"] = json!(link);
        let (status, body) = call(&app, Method::POST, "/spools", Some(new)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{link}: {body}");
    }
    let mut good = edit.clone();
    good["source_url"] = json!(" https://example.com/pla?color=charcoal ");
    let (status, f) = call(&app, Method::PUT, &uri, Some(good)).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["source_url"], "https://example.com/pla?color=charcoal");
    // One saved before this was checked still reads, and can be fixed.
    pool.run(rollcall::db::q(
        "UPDATE filaments SET source_url = 'javascript:alert(1)'",
    ))
    .await
    .unwrap();
    let (status, f) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(f["source_url"], "javascript:alert(1)");
    let (status, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let (status, f) = call(&app, Method::PUT, &uri, Some(edit.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert!(f["source_url"].is_null());
    let (status, _) = call(
        &app,
        Method::PUT,
        "/filaments/00000000-0000-7000-8000-000000000000",
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A filament's finish and its colors: more than two, in order, with the
/// two fields from before kept in step for clients that only know those.
#[tokio::test]
async fn filament_finish_and_colors() {
    let pool = test_db().await;
    let app = app(pool).await;

    // All of it when adding a spool, with the lot number.
    let mut body = new_spool("Sunset", "#000000", 1000.0);
    body["filament"]["product_name"] = json!("PLA Silk+");
    body["filament"]["color_hexes"] = json!(["#ff0000", "ffa500", "nope", "#FFFF00"]);
    body["filament"]["multi_color"] = json!("gradient");
    body["filament"]["finish"] = json!("silk");
    body["filament"]["td_value"] = json!(4.5);
    body["lot_number"] = json!("L-2026-11");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["lot_number"], "L-2026-11");
    assert_eq!(spool["finish"], "silk");
    assert_eq!(spool["multi_color"], "gradient");
    assert_eq!(spool["td_value"], 4.5);
    // The list wins over color_hex, and what isn't a color is left out.
    let colors = json!(["#FF0000", "#FFA500", "#FFFF00"]);
    assert_eq!(spool["color_hexes"], colors);
    assert_eq!(spool["color_hex"], "#FF0000");
    assert_eq!(spool["color_hex_secondary"], "#FFA500");
    let uri = format!("/filaments/{}", spool["filament_id"].as_str().unwrap());
    let (_, f) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(f["color_hexes"], colors);
    assert_eq!(f["color_hex_secondary"], "#FFA500");
    assert_eq!(f["finish"], "silk");
    assert_eq!(f["multi_color"], "gradient");
    let (_, list) = call(&app, Method::GET, "/filaments", None).await;
    assert_eq!(list[0]["color_hexes"], colors);

    // A client from before sends the two colors it knows and nothing
    // else: the third color, the finish and the kind stay.
    let old = json!({
        "brand_name": f["brand_name"], "material_code": f["material_code"],
        "product_name": f["product_name"], "color_name": "Sunset",
        "color_hex": "#FF0000", "color_hex_secondary": "#FFA500", "diameter_mm": 1.75
    });
    let (status, f) = call(&app, Method::PUT, &uri, Some(old.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["color_hexes"], colors);
    assert_eq!(f["finish"], "silk");
    assert_eq!(f["multi_color"], "gradient");
    // Sent as null, they're cleared.
    let mut clear = old.clone();
    clear["finish"] = Value::Null;
    clear["multi_color"] = Value::Null;
    let (_, f) = call(&app, Method::PUT, &uri, Some(clear)).await;
    assert_eq!(f["finish"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    assert_eq!(f["color_hexes"], colors);
    // Without its second color it has one color, and no kind.
    let mut one = old.clone();
    one["color_hex_secondary"] = Value::Null;
    one["multi_color"] = json!("coextruded");
    let (_, f) = call(&app, Method::PUT, &uri, Some(one)).await;
    assert_eq!(f["color_hexes"], json!(["#FF0000"]));
    assert_eq!(f["color_hex_secondary"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    // A list replaces them all; an empty one leaves no color.
    let mut list = old.clone();
    list["color_hexes"] = json!(["#111", "#222", "#333", "#444"]);
    list["multi_color"] = json!("coextruded");
    list["finish"] = json!("matte");
    let (_, f) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(
        f["color_hexes"],
        json!(["#111111", "#222222", "#333333", "#444444"])
    );
    assert_eq!(f["color_hex"], "#111111");
    assert_eq!(f["multi_color"], "coextruded");
    let (_, s) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["color_hexes"], f["color_hexes"]);
    assert_eq!(s["finish"], "matte");
    list["color_hexes"] = json!([]);
    let (_, f) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(f["color_hexes"], json!([]));
    assert_eq!(f["color_hex"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    // Too many colors, or a finish that isn't one, is refused.
    list["color_hexes"] = json!([
        "#1", "#111", "#222", "#333", "#444", "#555", "#666", "#777", "#888", "#999"
    ]);
    let (status, body) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    list["color_hexes"] = json!(["#111"]);
    list["finish"] = json!("shiny");
    let (status, _) = call(&app, Method::PUT, &uri, Some(list)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Left out for a new filament, the finish and the kind are what its
    // names say; sent as null they stay unknown.
    let mut guessed = new_spool("Galaxy Purple", "#4b0082", 1000.0);
    guessed["filament"]["product_name"] = json!("PLA Dual Color");
    guessed["filament"]["color_hex_secondary"] = json!("#00ffff");
    let (_, g) = call(&app, Method::POST, "/spools", Some(guessed)).await;
    assert_eq!(g["finish"], "sparkle", "{g}");
    assert_eq!(g["multi_color"], "coextruded");
    assert_eq!(g["color_hexes"], json!(["#4B0082", "#00FFFF"]));
    let mut unknown = new_spool("Silk Gold", "#d4af37", 1000.0);
    unknown["filament"]["finish"] = Value::Null;
    let (_, u) = call(&app, Method::POST, "/spools", Some(unknown)).await;
    assert_eq!(u["finish"], Value::Null, "{u}");
    assert_eq!(u["color_hexes"], json!(["#D4AF37"]));
    let (_, plain) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Jade White", "#ffffff", 1000.0)),
    )
    .await;
    assert_eq!(plain["finish"], Value::Null);
    assert_eq!(plain["multi_color"], Value::Null);

    // Spools by finish.
    let names = |list: &Value| -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|s| s["color_name"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, list) = call(&app, Method::GET, "/spools?finish=sparkle", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(names(&list), ["Galaxy Purple"]);
    let (_, list) = call(&app, Method::GET, "/spools?finish=matte&q=sunset", None).await;
    assert_eq!(names(&list), ["Sunset"]);
    let (_, list) = call(&app, Method::GET, "/spools?finish=glow", None).await;
    assert_eq!(names(&list), [""; 0]);
    let (status, _) = call(&app, Method::GET, "/spools?finish=shiny", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn filament_catalog() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, r) = call(&app, Method::GET, "/catalog?q=galaxy%20black", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["status"]["version"], "2026.11.28");
    assert_eq!(
        r["share_url"], "https://github.com/tronyx/rollcalldb",
        "where Share this filament opens its form"
    );
    assert_eq!(
        r["status"]["entries"], 6,
        "the color with no filament is left out"
    );
    let found = r["results"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    let e = &found[0];
    assert_eq!(
        e["color_name"], "Galaxy Black",
        "discontinued colors come last"
    );
    assert_eq!(e["brand_name"], "Prusament");
    assert_eq!(e["source"], "ofd", "the Open Filament Database comes first");
    assert_eq!(e["material_code"], "PLA");
    assert_eq!(e["product_name"], "PLA");
    assert_eq!(e["color_hex"], "#3D3E3D");
    assert_eq!(e["td_value"], 0.3, "filled in from SpoolmanDB");
    assert_eq!(e["color_hexes"], json!(["#3D3E3D"]));
    assert_eq!(e["multi_color"], Value::Null);
    assert_eq!(e["finish"], "sparkle", "the name says so");
    assert_eq!(e["nozzle_temp_min_c"], 205);
    assert_eq!(e["bed_temp_max_c"], 60);
    assert_eq!(e["drying_time_min"], 240);
    assert_eq!(e["density_g_cm3"], 1.24);
    assert_eq!(
        e["sizes"],
        // The 750 g size is only SpoolmanDB's: a correction to the
        // Open Filament Database's id can't change it.
        json!([
            {
                "weight_g": 1000.0, "diameter_mm": 1.75, "tare_g": 193.0, "discontinued": false,
                "from_id": null, "barcodes": ["8594173675339"]
            },
            {
                "weight_g": 750.0, "diameter_mm": 1.75, "tare_g": 180.0, "discontinued": false,
                "from_id": "spoolmandb:prusament_pla_galaxyblack", "barcodes": []
            },
            {
                "weight_g": 2000.0, "diameter_mm": 1.75, "tare_g": null, "discontinued": false,
                "from_id": null, "barcodes": []
            },
            {
                "weight_g": 1000.0, "diameter_mm": 2.85, "tare_g": null, "discontinued": false,
                "from_id": null, "barcodes": []
            }
        ])
    );
    assert_eq!(found[1]["discontinued"], true);
    let names: Vec<_> = r["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["entries"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        names,
        [("Open Filament Database", 6), ("SpoolmanDB", 5)],
        "the row with no brand is left out"
    );

    // Colors only SpoolmanDB has.
    let (_, r) = call(&app, Method::GET, "/catalog?q=jade%20white", None).await;
    let e = &r["results"][0];
    assert_eq!(e["source"], "spoolmandb");
    assert_eq!(e["id"], "spoolmandb:bambulab_pla_jadewhite");
    assert_eq!(e["brand_name"], "Bambu Lab");
    assert_eq!(e["color_name"], "Jade White");
    assert_eq!(e["color_hex"], "#FFFFFF");
    assert_eq!(e["nozzle_temp_min_c"], 190);
    assert_eq!(e["nozzle_temp_max_c"], 230);
    assert_eq!(e["bed_temp_min_c"], 60);
    assert_eq!(e["bed_temp_max_c"], 60);
    assert_eq!(
        e["sizes"],
        json!([
            { "weight_g": 1000.0, "diameter_mm": 1.75, "tare_g": 250.0, "discontinued": false, "from_id": null, "barcodes": [] },
            { "weight_g": 500.0, "diameter_mm": 1.75, "tare_g": null, "discontinued": false, "from_id": null, "barcodes": [] }
        ])
    );
    let (_, r) = call(&app, Method::GET, "/catalog?q=polymaker%20tpu", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "TPU");
    assert_eq!(e["product_name"], "Flexible (TPU)");
    assert_eq!(e["color_hex"], "#0000FF", "the first of several colors");
    assert_eq!(e["color_hexes"], json!(["#0000FF", "#00FF00"]));
    assert_eq!(e["multi_color"], "coextruded", "side by side in the strand");
    assert_eq!(e["finish"], Value::Null);

    // What a source says about the finish and the colors comes along:
    // SpoolmanDB's flags and color list, and a material Rollcall ships
    // under the same code.
    let (_, r) = call(&app, Method::GET, "/catalog?q=extrudr%20neon", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "PCTG");
    assert_eq!(e["finish"], "translucent", "which says more than glossy");
    assert_eq!(e["td_value"], 6.5);
    assert_eq!(e["color_hexes"], json!(["#39FF14"]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=esun%20rainbow", None).await;
    let e = &r["results"][0];
    assert_eq!(e["finish"], "matte");
    assert_eq!(e["multi_color"], "gradient", "one after another along it");
    assert_eq!(
        e["color_hexes"],
        json!(["#FF0000", "#FFFF00", "#00FF00", "#0000FF"])
    );
    assert_eq!(e["color_hex"], "#FF0000");
    // The Open Filament Database's traits, and a list where it has one.
    let (_, r) = call(&app, Method::GET, "/catalog?q=esun%20gold-silver", None).await;
    let e = &r["results"][0];
    assert_eq!(e["source"], "ofd");
    assert_eq!(e["finish"], "silk");
    assert_eq!(e["multi_color"], "coextruded");
    assert_eq!(e["color_hexes"], json!(["#D4AF37", "#C0C0C0"]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=prusament%20clear", None).await;
    let e = &r["results"][0];
    assert_eq!(e["finish"], "translucent");
    assert_eq!(e["color_hex"], "#F2F2F2");
    assert_eq!(e["multi_color"], Value::Null);

    let (_, r) = call(&app, Method::GET, "/catalog?q=ESUN%20pla%2B", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "PLA");
    assert_eq!(e["product_name"], "PLA+");
    assert_eq!(e["color_hex"], Value::Null, "not a hex color");
    assert_eq!(e["bed_temp_min_c"], 0);
    assert_eq!(e["print_speed_max_mm_s"], 100);
    let (_, r) = call(&app, Method::GET, "/catalog?q=", None).await;
    assert_eq!(r["results"], json!([]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=nothing%20like%20this", None).await;
    assert_eq!(r["results"], json!([]));
    let long = "x".repeat(201);
    let (status, _) = call(&app, Method::GET, &format!("/catalog?q={long}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(r["enabled"], true);

    // Turned off, it says so with a normal answer rather than an error, so
    // the page that asks on every load leaves nothing in the console.
    let mut off = state(test_db().await);
    off.catalog = Arc::new(
        rollcall::catalog::Catalog::new(rollcall::config::CatalogConfig {
            urls: Vec::new(),
            cache: test_upload_dir().join("catalog.json.gz"),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: Vec::new(),
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    let app = signed_in(off).await;
    for uri in ["/catalog?limit=1", "/catalog?q=galaxy%20black"] {
        let (status, r) = call(&app, Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        assert_eq!(
            r,
            json!({
                "enabled": false, "results": [], "status": null, "sources": [],
                "share_url": null
            })
        );
    }
}

/// A download is kept, so the catalog works when no address answers.
#[tokio::test]
async fn filament_catalog_keeps_a_copy() {
    use rollcall::{catalog::Catalog, config::CatalogConfig};
    let cache = test_upload_dir().join("sub").join("catalog.json.gz");
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ofd-all.json");
    let first = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into(), fixture.into()],
            cache: cache.clone(),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: cache.with_file_name("spoolmandb.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: Vec::new(),
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    assert_eq!(first.search("orange", 5).await.unwrap().results.len(), 1);
    assert!(cache.exists());

    let offline = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: cache.clone(),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: cache.with_file_name("spoolmandb.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: Vec::new(),
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    assert_eq!(offline.search("orange", 5).await.unwrap().results.len(), 1);

    let nothing = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: test_upload_dir().join("none.json.gz"),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: test_upload_dir().join("none.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: Vec::new(),
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    assert!(nothing.search("orange", 5).await.is_err());

    // One source that answers is enough.
    let half = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: test_upload_dir().join("none.json.gz"),
            spoolmandb_urls: vec![
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/spoolmandb-filaments.json"
                )
                .into(),
            ],
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: Vec::new(),
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    let r = half.search("jade", 5).await.unwrap();
    assert_eq!(r.results.len(), 1);
    assert_eq!(r.status.name, "SpoolmanDB");
}

/// A spool of a filament you already have, added with its product page,
/// gives the filament that page when it has none, and never replaces one.
#[tokio::test]
async fn a_product_page_is_kept_on_a_filament_that_had_none() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, first) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Teal", "#008080", 1000.0)),
    )
    .await;
    let filament = first["filament_id"].as_str().unwrap().to_string();

    let mut again = new_spool("Teal", "#008080", 1000.0);
    again["filament"]["source_url"] = json!("https://example.com/petg-hf-teal");
    let (status, second) = call(&app, Method::POST, "/spools", Some(again)).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second["filament_id"], filament);
    let (_, f) = call(&app, Method::GET, &format!("/filaments/{filament}"), None).await;
    assert_eq!(f["source_url"], "https://example.com/petg-hf-teal");

    let mut other = new_spool("Teal", "#008080", 1000.0);
    other["filament"]["source_url"] = json!("https://example.org/somewhere-else");
    let (_, third) = call(&app, Method::POST, "/spools", Some(other)).await;
    assert_eq!(third["filament_id"], filament);
    let (_, f) = call(&app, Method::GET, &format!("/filaments/{filament}"), None).await;
    assert_eq!(f["source_url"], "https://example.com/petg-hf-teal");
}

/// Some stores sell every color on one page. Each color is a filament of its
/// own, and keeps the page; the same color joins the one you have, even when
/// the page's product name reads differently now.
#[tokio::test]
async fn colors_that_share_a_product_page_stay_apart() {
    let pool = test_db().await;
    let app = app(pool).await;
    let page = "https://example.com/hyper-pla-every-color";
    let add = |color: &str, hex: &str, product: &str| {
        let mut body = new_spool(color, hex, 1000.0);
        body["filament"]["product_name"] = json!(product);
        body["filament"]["source_url"] = json!(page);
        body
    };
    let mut ids = Vec::new();
    for (color, hex, product) in [
        ("White", "#ffffff", "Hyper PLA"),
        ("Black", "#000000", "Hyper PLA"),
        ("Black", "#000000", "Hyper PLA"),
        ("white", "#ffffff", "Hyper Series PLA"),
    ] {
        let (status, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(add(color, hex, product)),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
        ids.push(s["filament_id"].as_str().unwrap().to_string());
    }
    assert_ne!(ids[0], ids[1], "black joined white");
    assert_eq!(ids[1], ids[2]);
    assert_eq!(ids[0], ids[3]);
    for (id, color) in [(&ids[0], "White"), (&ids[1], "Black")] {
        let (_, f) = call(&app, Method::GET, &format!("/filaments/{id}"), None).await;
        assert_eq!(f["color_name"], color, "{f}");
        assert_eq!(f["source_url"], page, "{f}");
    }

    // A filament added by hand can be given the page too.
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 1000.0)),
    )
    .await;
    let id = red["filament_id"].as_str().unwrap();
    let mut with_page = new_spool("Red", "#ff0000", 1000.0)["filament"].clone();
    with_page["source_url"] = json!(page);
    let (status, f) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{id}"),
        Some(with_page),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["source_url"], page, "{f}");
}

/// What you paid for a filament before: a kilo's price from each of your own
/// spools of it, newest first, with the lowest, average and latest kept apart
/// per currency.
#[tokio::test]
async fn prices_paid_for_a_filament() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (carol, _) = as_user(&pool, "carol").await;
    let (dave, _) = as_user(&pool, "dave").await;
    let add = async |app: &Router, extra: Value| {
        let mut body = new_spool("Black", "000", 800.0);
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (code, s) = call(app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
        s
    };
    // 1 kg for 25 in March, on a shelf Alice shares.
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let first = add(
        &alice,
        json!({
            "purchase_price": 25, "purchase_date": "2026-03-01", "vendor": "the shop",
            "location_id": shelf_id
        }),
    )
    .await;
    let filament = first["filament_id"].as_str().unwrap().to_string();
    let uri = format!("/filaments/{filament}/prices");
    // Two 1 kg rolls for 40 in June, on sale, used up: 20 a kilo.
    add(
        &alice,
        json!({
            "purchase_price": 40, "purchase_date": "2026-06-01", "spool_count": 2,
            "initial_weight_g": 2000, "remaining_weight_g": 0, "status": "empty",
            "discounted": true, "discount_note": "Black Friday"
        }),
    )
    .await;
    // 0.5 kg for 15 in May, archived: 30 a kilo.
    add(
        &alice,
        json!({
            "purchase_price": 15, "purchase_date": "2026-05-01",
            "initial_weight_g": 500, "remaining_weight_g": 100, "status": "archived"
        }),
    )
    .await;
    // In euros, with no purchase date: dated when it was added.
    let euro = add(&alice, json!({ "purchase_price": 18, "currency": "EUR" })).await;
    // No price: left out.
    add(&alice, json!({ "purchase_price": null })).await;

    let (code, r) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(code, StatusCode::OK, "{r}");
    let points = r["points"].as_array().unwrap();
    assert_eq!(points.len(), 4, "{r}");
    // The day it was added, in UTC.
    let today = euro["created_at"].as_str().unwrap()[..10].to_string();
    let dates: Vec<&str> = points.iter().map(|p| p["date"].as_str().unwrap()).collect();
    assert_eq!(
        dates,
        [today.as_str(), "2026-06-01", "2026-05-01", "2026-03-01"]
    );
    assert_eq!(points[0]["currency"], "EUR");
    assert_eq!(points[0]["undated"], true);
    assert_eq!(points[0]["price_per_kg"], 18.0);
    assert_eq!(points[1]["undated"], false);
    assert_eq!(points[1]["price_per_kg"], 20.0);
    assert_eq!(points[1]["price_paid"], 40.0);
    assert_eq!(points[1]["spool_count"], 2);
    assert_eq!(points[1]["weight_g"], 2000.0);
    assert_eq!(points[1]["discounted"], true);
    assert_eq!(points[1]["discount_note"], "Black Friday");
    assert_eq!(points[1]["lowest"], true);
    assert_eq!(points[2]["price_per_kg"], 30.0);
    assert_eq!(points[2]["lowest"], false);
    assert_eq!(points[3]["price_per_kg"], 25.0);
    assert_eq!(points[3]["vendor"], "the shop");
    assert_eq!(points[0]["lowest"], true);

    // Each currency on its own, never converted.
    let currencies = r["currencies"].as_array().unwrap();
    assert_eq!(currencies.len(), 2, "{r}");
    assert_eq!(currencies[0]["currency"], "EUR");
    assert_eq!(currencies[0]["lowest"], 18.0);
    assert_eq!(currencies[0]["average"], 18.0);
    assert_eq!(currencies[0]["latest"], 18.0);
    assert_eq!(currencies[0]["count"], 1);
    assert_eq!(currencies[1]["currency"], "USD");
    assert_eq!(currencies[1]["lowest"], 20.0);
    // 80 paid for 3.5 kg in all.
    assert_eq!(currencies[1]["average"], 22.86);
    assert_eq!(currencies[1]["latest"], 20.0);
    assert_eq!(currencies[1]["count"], 3);

    // Someone Alice shares her spools with sees none of her prices, even
    // allowed to edit them.
    let (code, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{shelf_id}/shares"),
        Some(json!({ "username": "carol", "access": "edit" })),
    )
    .await;
    assert!(code.is_success());
    let (code, seen) = call(&carol, Method::GET, &uri, None).await;
    assert_eq!(code, StatusCode::OK, "{seen}");
    assert_eq!(seen["points"], json!([]), "{seen}");
    assert_eq!(seen["currencies"], json!([]), "{seen}");
    // Alice still sees all of hers.
    let (_, r) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(r["points"].as_array().unwrap().len(), 4, "{r}");

    // A filament you can't see at all isn't there.
    let (code, _) = call(&dave, Method::GET, &uri, None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    let (code, _) = call(
        &alice,
        Method::GET,
        &format!("/filaments/{}/prices", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

/// One purchase is one price, even once its rolls are taken out one by one;
/// a free spool or a gift is nothing paid; equal prices are all the lowest;
/// two buys on one day list the one added last first.
#[tokio::test]
async fn prices_paid_fold_a_split_purchase_and_skip_free_spools() {
    let pool = test_db().await;
    let app = app(pool).await;
    let add = async |extra: Value| {
        let mut body = new_spool("Black", "000", 800.0);
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (code, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
        s
    };
    // Three sealed rolls of 333.33 g for 10.00 in all, with no purchase date.
    let pack = add(json!({
        "purchase_price": 10, "spool_count": 3, "initial_weight_g": 1000,
        "remaining_weight_g": 1000, "status": "sealed"
    }))
    .await;
    let filament = pack["filament_id"].as_str().unwrap().to_string();
    let pack_id = pack["id"].as_str().unwrap().to_string();
    let uri = format!("/filaments/{filament}/prices");
    // Open two of them: each comes out into an entry of its own.
    let mut opened = Vec::new();
    for (count, weight) in [(3, json!(1000)), (2, json!(666.67))] {
        let (code, one) = call(
            &app,
            Method::PUT,
            &format!("/spools/{pack_id}"),
            Some(json!({
                "filament_id": filament, "status": "active", "initial_weight_g": weight,
                "spool_count": count, "purchase_price": 10, "currency": "USD"
            })),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{one}");
        assert_ne!(one["id"], pack["id"], "{one}");
        // Dated as the pack, not the day it was opened.
        assert_eq!(one["created_at"], pack["created_at"], "{one}");
        opened.push(one);
    }
    let (_, r) = call(&app, Method::GET, &uri, None).await;
    let points = r["points"].as_array().unwrap();
    assert_eq!(points.len(), 1, "{r}");
    assert_eq!(points[0]["price_per_kg"], 10.0, "{r}");
    assert_eq!(points[0]["price_paid"], 10.0, "{r}");
    assert_eq!(points[0]["spool_count"], 3, "{r}");
    assert_eq!(points[0]["weight_g"], 1000.0, "{r}");
    assert_eq!(points[0]["undated"], true, "{r}");
    assert_eq!(points[0]["spool_ids"].as_array().unwrap().len(), 3, "{r}");
    assert_eq!(r["currencies"][0]["lowest"], 10.0, "{r}");

    // Free, or a gift: nothing paid, so left out.
    add(json!({ "purchase_price": 0, "purchase_date": "2026-02-01" })).await;
    add(json!({ "purchase_price": 5, "purchase_date": "2026-02-02", "acquisition": "gift" })).await;
    let (_, r) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(r["points"].as_array().unwrap().len(), 1, "{r}");

    // Two buys on one day: the one added last first. Equal lowest prices are
    // both marked.
    add(json!({ "purchase_price": 10, "purchase_date": "2026-04-01", "vendor": "A" })).await;
    add(json!({ "purchase_price": 12, "purchase_date": "2026-04-01", "vendor": "B" })).await;
    let (_, r) = call(&app, Method::GET, &uri, None).await;
    let points = r["points"].as_array().unwrap();
    assert_eq!(points.len(), 3, "{r}");
    assert_eq!(points[1]["vendor"], "B", "{r}");
    assert_eq!(points[2]["vendor"], "A", "{r}");
    assert_eq!(points[0]["lowest"], true, "{r}");
    assert_eq!(points[1]["lowest"], false, "{r}");
    assert_eq!(points[2]["lowest"], true, "{r}");
}

/// "Find it" asks where a filament is on its maker's own site.
#[tokio::test]
async fn a_filaments_page_on_its_makers_site() {
    let links = test_upload_dir().join("links-in.json");
    std::fs::write(
        &links,
        json!({ "links": { "v-galaxy-black": {
            "page": "https://www.prusa3d.com/product/galaxy-black/",
            "color_url": "https://www.prusa3d.com/product/galaxy-black/",
            "checked": chrono::Utc::now().date_naive().to_string(),
        }}})
        .to_string(),
    )
    .unwrap();
    let pool = test_db().await;
    let mut s = state(pool);
    s.catalog = Arc::new(
        rollcall::catalog::Catalog::new(rollcall::config::CatalogConfig {
            urls: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ofd-all.json").into()],
            cache: test_upload_dir().join("catalog.json.gz"),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            links_urls: vec![links.display().to_string()],
            links_cache: test_upload_dir().join("links.json"),
            share_url: None,
        })
        .unwrap(),
    );
    let app = signed_in(s).await;
    let mut ids = Vec::new();
    for color in ["Galaxy Black", "Lipstick Red"] {
        let mut spool = new_spool(color, "#3D3E3D", 1000.0);
        spool["filament"]["brand_name"] = json!("Prusament");
        spool["filament"]["material_code"] = json!("PLA");
        spool["filament"]["product_name"] = json!("PLA");
        let (status, made) = call(&app, Method::POST, "/spools", Some(spool)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        ids.push(made["filament_id"].as_str().unwrap().to_string());
    }
    let uri = |id: &str| format!("/filaments/{id}/maker-page");
    // The catalog loads in the background, from the first time it's asked.
    let mut page = Value::Null;
    for _ in 0..50 {
        let (status, r) = call(&app, Method::GET, &uri(&ids[0]), None).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        page = r["page"].clone();
        if !page.is_null() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(
        page,
        json!({ "url": "https://www.prusa3d.com/product/galaxy-black/", "this_color": true })
    );
    let (_, r) = call(&app, Method::GET, &uri(&ids[1]), None).await;
    assert_eq!(r, json!({ "page": null }));
    let nobodys = uri(&uuid::Uuid::new_v4().to_string());
    let (status, _) = call(&app, Method::GET, &nobodys, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
