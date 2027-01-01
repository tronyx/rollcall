//! Backups: making, restoring, pruning, checking, copying to S3-compatible storage, and password protection.

use super::*;

/// Panics listing where two JSON values differ.
fn assert_same(a: &Value, b: &Value) {
    fn walk(path: String, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                    let n = Value::Null;
                    walk(
                        format!("{path}.{k}"),
                        x.get(k).unwrap_or(&n),
                        y.get(k).unwrap_or(&n),
                        out,
                    );
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    walk(format!("{path}[{i}]"), p, q, out);
                }
            }
            _ if a != b => out.push(format!("{path}: {a} != {b}")),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(String::new(), a, b, &mut out);
    assert!(out.is_empty(), "differences:\n{}", out.join("\n"));
}

/// Everything an account sees, for comparing before and after a restore.
async fn snapshot(app: &Router) -> Value {
    let mut out = serde_json::Map::new();
    for path in [
        "/spools",
        "/locations",
        "/printers",
        "/settings",
        "/equipment",
        "/brands",
        "/materials",
        "/stats",
        "/users",
        "/admin/settings",
        "/custom-fields",
        "/label-templates",
    ] {
        let (status, mut body) = call(app, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        // Shared lists sort by name, and collations differ between databases.
        if let ("/brands" | "/materials", Some(list)) = (path, body.as_array_mut()) {
            list.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        }
        out.insert(path.into(), body);
    }
    let spools = out["/spools"].as_array().unwrap().clone();
    for s in spools {
        let id = s["id"].as_str().unwrap();
        for sub in ["weight-events", "humidity"] {
            let path = format!("/spools/{id}/{sub}");
            let (status, body) = call(app, Method::GET, &path, None).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            out.insert(path, body);
        }
        let fil = s["filament_id"].as_str().unwrap();
        let path = format!("/filaments/{fil}/tuned");
        out.insert(path.clone(), call(app, Method::GET, &path, None).await.1);
        let path = format!("/photos?spool_id={id}");
        out.insert(path.clone(), call(app, Method::GET, &path, None).await.1);
    }
    Value::Object(out)
}

/// A backup holds every table and photo; restoring it puts back exactly
/// what was there, after later changes, and the weight-event ids carry on.
#[tokio::test]
async fn backup_and_restore() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;

    // Some of everything.
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry box", "kind": "dry_box" })),
    )
    .await;
    let mut spool = new_spool("Galaxy Black", "#101010", 1000.0);
    spool["location_id"] = loc["id"].clone();
    spool["purchase_price"] = json!(24.99);
    spool["purchase_date"] = json!("2026-10-01");
    // A finish, several colors and a material of its own, which the
    // comparison below finds again after the restore.
    spool["filament"]["material_code"] = json!("PETG-GALAXY");
    spool["filament"]["color_hexes"] = json!(["#101010", "#3D3E3D", "#7A7A7A"]);
    spool["filament"]["multi_color"] = json!("gradient");
    let (status, s1) = call(&app, Method::POST, "/spools", Some(spool)).await;
    assert_eq!(status, StatusCode::CREATED, "{s1}");
    assert_eq!(s1["finish"], "sparkle");
    assert_eq!(s1["color_hexes"].as_array().unwrap().len(), 3);
    let id = s1["id"].as_str().unwrap().to_string();
    let (_, _) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "#ffffff", 750.0)),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -12.5 })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/humidity"),
        Some(json!({ "humidity_pct": 23.5, "temperature_c": 21.2 })),
    )
    .await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true })),
    )
    .await;
    let fil = s1["filament_id"].as_str().unwrap();
    let (status, t) = call(&app, Method::PUT, &format!("/filaments/{fil}/tuned"), Some(json!({ "printer_id": printer["id"], "nozzle_temp_c": 215, "flow_ratio": 0.98, "verified": true }))).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";
    let (_, field) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Dryer", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}/custom"),
        Some(json!({ field_id: "Sunlu" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": "Small", "design": { "width_mm": 40, "lines": [] } })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, photo) = upload(
        &app,
        &[("spool_id", &id), ("caption", "Top")],
        Some(("a.png", png)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{photo}");
    let (status, tagged) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/tags"),
        Some(json!({ "uid": "04A23B4C" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tagged}");
    // An invoice PDF kept on an order.
    let (_, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase", "unit_price": 12 }] })),
    )
    .await;
    let order_id = order["id"].as_str().unwrap().to_string();
    let (status, doc) = call(
        &app,
        Method::POST,
        &format!("/orders/{order_id}/documents"),
        Some(json!({ "pdf": "JVBERi0xLjQKJSVFT0YK" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    let doc_file = format!(
        "/orders/{order_id}/documents/{}/file",
        doc["id"].as_str().unwrap()
    );

    let before = snapshot(&app).await;

    // Back up, then change things.
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["backups"][0]["name"], name);
    assert!(overview["settings"]["last_backup_at"].is_string());

    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 500.0)),
    )
    .await;
    assert_ne!(snapshot(&app).await, before);
    std::fs::remove_dir_all(uploads.join("documents")).unwrap();
    assert_eq!(get_bytes(&app, &doc_file).await.0, StatusCode::NOT_FOUND);

    // Restore from the list.
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spools"], 2);
    // The photo and the invoice PDF.
    assert_eq!(r["photos"], 2);
    assert_eq!(snapshot(&app).await, before);
    let photo_file = format!("/photos/{}/file", photo["id"].as_str().unwrap());
    let req = Request::builder()
        .uri(&photo_file)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        &resp.into_body().collect().await.unwrap().to_bytes()[..],
        png
    );
    let (status, _, pdf) = get_bytes(&app, &doc_file).await;
    assert_eq!(status, StatusCode::OK);
    assert!(pdf.starts_with(b"%PDF-"));

    // New weight events get new ids after a restore.
    let (status, w) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "correction", "delta_g": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{w}");

    // Restore by upload, too; a file that isn't a backup changes nothing.
    let zip = std::fs::read(backups.join(&name)).unwrap();
    for (body, expected) in [
        (b"not a zip".to_vec(), StatusCode::BAD_REQUEST),
        (zip, StatusCode::OK),
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/admin/restore")
            .header("content-type", "application/zip")
            .body(Body::from(body))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), expected);
    }
    assert_eq!(snapshot(&app).await, before);

    // Download and delete.
    let req = Request::builder()
        .uri(format!("/admin/backups/{name}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "application/zip");
    let (status, _) = call(&app, Method::GET, "/admin/backups/..%2Fsecret.zip", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/admin/backups/{name}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The schedule's settings.
    let (status, s) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": false, "interval_hours": 12, "keep": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["keep"], 3);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 0, "keep": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before spools could have several NFC tags kept one in
/// the spool's `nfc_uid`; restoring it brings that tag back.
#[tokio::test]
async fn an_older_backup_brings_its_nfc_tag() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (_, s) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = s["id"].as_str().unwrap().to_string();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Made the way an older version made it: no spool_tags, the tag in
    // the spool's row, and no manifest.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            data["tables"].as_object_mut().unwrap().remove("spool_tags");
            for s in data["tables"]["spools"].as_array_mut().unwrap() {
                s["nfc_uid"] = json!("04:a2:3b");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(s["tag_uids"], json!(["04A23B"]), "{s}");
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before customer_sources, with each Etsy buyer's id on
/// their customer, comes back with the id in customer_sources, so their
/// next Etsy order still finds them.
#[tokio::test]
async fn an_older_backup_keeps_its_etsy_buyers() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Robin" })),
    )
    .await;
    let id = c["id"].as_str().unwrap().to_string();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // As an older version made it: no customer_sources, the id on the row.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            let tables = data["tables"].as_object_mut().unwrap();
            tables.remove("customer_sources");
            tables.remove("customer_not_same");
            for c in tables["customers"].as_array_mut().unwrap() {
                c["etsy_buyer_id"] = json!("42");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let found: Vec<(String, uuid::Uuid)> = pool
        .all(rollcall::db::q(
            "SELECT external_id, customer_id FROM customer_sources WHERE source = 'etsy'",
        ))
        .await
        .unwrap();
    assert_eq!(found, vec![("42".to_string(), id.parse().unwrap())]);
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before default addresses comes back with each customer's
/// oldest address as their default, and no country code.
#[tokio::test]
async fn an_older_backup_brings_default_addresses() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Robin",
            "addresses": [
                { "label": "Home", "line1": "4 High St", "country_code": "GB" },
                { "label": "Work", "line1": "9 Dock Rd", "ships_default": true }
            ]
        })),
    )
    .await;
    let id = c["id"].as_str().unwrap().to_string();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // As an older version made it: no default or code columns.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            for a in data["tables"]["customer_addresses"].as_array_mut().unwrap() {
                let a = a.as_object_mut().unwrap();
                a.remove("ships_default");
                a.remove("bills_default");
                a.remove("country_code");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let (_, c) = call(&app, Method::GET, &format!("/customers/{id}"), None).await;
    assert_eq!(c["addresses"][0]["label"], "Home", "{c}");
    assert_eq!(c["addresses"][0]["ships_default"], true);
    assert_eq!(c["addresses"][0]["bills_default"], true);
    assert_eq!(c["addresses"][1]["ships_default"], false);
    assert!(c["addresses"][0]["country_code"].is_null());
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before items had a SKU has an Etsy item's in its notes: it
/// moves out of them. A note of your own that starts the same way stays.
#[tokio::test]
async fn an_older_backup_moves_etsy_skus_out_of_the_notes() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    for (source, number) in [("Etsy", json!("9001")), ("Market", json!(null))] {
        let (status, o) = call(
            &app,
            Method::POST,
            "/orders",
            Some(json!({ "source": source, "external_ref": number, "items": [
                { "description": "Dragon", "notes": "SKU DRG-1" },
                { "description": "Stand", "notes": "Black please" }
            ] })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{o}");
    }
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            for i in data["tables"]["order_items"].as_array_mut().unwrap() {
                let i = i.as_object_mut().unwrap();
                i.remove("sku");
                i.remove("source_item");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    let of = |source: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|o| o["source"] == source)
            .unwrap()["items"]
            .clone()
    };
    let etsy = of("Etsy");
    assert_eq!(etsy[0]["sku"], "DRG-1", "{etsy}");
    assert_eq!(etsy[0]["notes"], Value::Null);
    assert_eq!(etsy[1]["sku"], Value::Null);
    assert_eq!(etsy[1]["notes"], "Black please");
    let mine = of("Market");
    assert_eq!(mine[0]["sku"], Value::Null, "{mine}");
    assert_eq!(mine[0]["notes"], "SKU DRG-1");
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before orders had a delivery method comes back with its
/// orders shipping, except one waiting for pickup or with Pickup as its
/// carrier: read whole, or streamed as a backup from 0.8 is.
#[tokio::test]
async fn an_older_backup_works_out_how_orders_are_delivered() {
    for streamed in [false, true] {
        older_backup_delivery(streamed).await;
    }
}

async fn older_backup_delivery(streamed: bool) {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let mut ids = vec![];
    for body in [
        json!({ "status": "pickup" }),
        json!({ "status": "ready", "carrier": " pickup " }),
        json!({ "status": "ready", "carrier": "USPS" }),
        json!({ "status": "ready", "delivery_method": "delivery" }),
    ] {
        let (status, o) = call(&app, Method::POST, "/orders", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{o}");
        ids.push(o["id"].as_str().unwrap().to_string());
    }
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Made the way an older version made it: no delivery_method, and no
    // manifest. Streamed, the text is cut as it is, since writing the JSON
    // out again would sort its keys and it would be read whole.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            if streamed {
                let text = String::from_utf8(d).unwrap();
                let mut out = text.clone();
                for m in ["ship", "pickup", "delivery"] {
                    for (a, b) in [
                        (format!(",\"delivery_method\":\"{m}\""), ""),
                        (format!("\"delivery_method\":\"{m}\","), ""),
                    ] {
                        out = out.replace(&a, b);
                    }
                }
                assert_ne!(out, text);
                // The order's history names it too, inside its own text.
                assert!(!out.contains("\"delivery_method\":"));
                return (n, out.into_bytes());
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            // Nor the day it was ordered.
            for o in data["tables"]["orders"].as_array_mut().unwrap() {
                o.as_object_mut().unwrap().remove("delivery_method");
                o.as_object_mut().unwrap().remove("ordered_on");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let mut got = vec![];
    for id in &ids {
        let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
        got.push(o["delivery_method"].clone());
        // It comes back ordered the day it was made.
        let made = o["created_at"].as_str().unwrap();
        assert_eq!(o["ordered_on"], made[..10], "{o}");
    }
    assert_eq!(
        got,
        json!(["pickup", "pickup", "ship", "ship"])
            .as_array()
            .unwrap()
            .clone(),
        "streamed: {streamed}"
    );
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before a channel's address was a saved secret has it in
/// the channel's row; restoring it puts the address back.
#[tokio::test]
async fn an_older_backup_brings_its_channel_address() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "discord", "name": "Shop", "url": "https://discord.example/api/webhooks/1/x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Made the way an older version made it: the address in the row.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            for c in data["tables"]["notification_channels"]
                .as_array_mut()
                .unwrap()
            {
                c["url"] = json!("https://discord.example/api/webhooks/2/y");
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert_eq!(
        channels[0]["url"], "https://discord.example/api/webhooks/2/y",
        "{channels}"
    );
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before Rollcall remembered whether a connection was on
/// when its connector was removed has no such column: it restores as "wasn't
/// on", so the form opens with Connected unticked.
#[tokio::test]
async fn an_older_backup_remembers_no_connection_as_on() {
    use rollcall::db::q;
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Voron"})),
    )
    .await;
    let id: uuid::Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let body = json!({"connector_id": null, "kind": "moonraker", "host": "voron.lan",
                      "enabled": false});
    let uri = format!("/printers/{id}/connection");
    let (status, saved) = call(&app, Method::PUT, &uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // As a connector's removal leaves a connection that was on.
    pool.run(
        q("UPDATE printer_connections SET helper_removed = $2, \
           enabled_before_removal = $2 WHERE printer_id = $1")
        .bind(id)
        .bind(true),
    )
    .await
    .unwrap();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Made the way an older version made it: without the column.
    let files = edit_data(&zip, |text| {
        assert!(text.contains(r#""enabled_before_removal":true"#), "{text}");
        text.replace(r#","enabled_before_removal":true"#, "")
            .replace(r#""enabled_before_removal":true,"#, "")
    });
    let (status, answer) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let c = rollcall::repo::connections::get(&pool, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (c.connector_removed, c.enabled_before_removal),
        (true, false),
        "{c:?}"
    );
    std::fs::remove_dir_all(backups).ok();
}

/// Restores `files` as a backup upload: the status and the answer.
pub(crate) async fn restore_upload(
    app: &Router,
    files: &[(String, Vec<u8>)],
) -> (StatusCode, String) {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// A backup's data edited as text, so its tables stay in the order they
/// were written in (a backup made since 0.8.0 is restored a row at a time
/// in that order), without its own list of contents.
pub(crate) fn edit_data(zip: &[u8], edit: impl Fn(String) -> String) -> Vec<(String, Vec<u8>)> {
    unzip(zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let text = String::from_utf8(d).unwrap();
            (n, edit(text).into_bytes())
        })
        .collect()
}

/// A backup made by 0.8.0 to 0.8.2, read a row at a time: a notification
/// channel's address in its row goes back as a saved secret.
#[tokio::test]
async fn a_streamed_backup_brings_its_channel_address() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "discord", "name": "Shop", "url": "https://discord.example/api/webhooks/1/x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();
    let files = edit_data(&zip, |text| {
        let at = text.find(r#""notification_channels":[{"#).unwrap()
            + r#""notification_channels":[{"#.len();
        assert!(
            text.find(r#""users":"#).unwrap() < at,
            "the tables aren't in the order they go back in"
        );
        format!(
            r#"{}"url":"https://discord.example/api/webhooks/2/y",{}"#,
            &text[..at],
            &text[at..]
        )
    });
    let (status, body) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert_eq!(
        channels[0]["url"], "https://discord.example/api/webhooks/2/y",
        "{channels}"
    );
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from a develop build that had Stripe payment links and a
/// WooCommerce store, with their keys among the saved secrets, restores
/// without them.
#[tokio::test]
async fn a_backup_with_removed_connections_restores_without_them() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Robin" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": c["id"], "items": [{ "description": "Dragon", "quantity": 1, "unit_price": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let zip = backup_zip(&app, &backups).await;
    let owner = uuid::Uuid::now_v7();
    let files = edit_data(&zip, |text| {
        assert!(text.contains(r#""orders":[{"#));
        let text = text.replacen(
            r#""orders":[{"#,
            r#""orders":[{"store_ref":"shop.example.com/1","#,
            1,
        );
        let text = text.replacen(
            r#""customers":["#,
            &format!(
                r#""stripe_accounts":[{{"owner_id":"{owner}","key_ending":"abcd","live":false,"created_at":"2026-12-30T12:00:00Z"}}],"stripe_links":[{{"id":"{owner}","amount":"5.00","state":"open"}}],"woo_accounts":[{{"owner_id":"{owner}","store_url":"https://shop.example.com","consumer_key":"ck_x","auto_sync":true,"created_at":"2026-12-30T12:00:00Z"}}],"customers":["#
            ),
            1,
        );
        let secret = format!(
            r#"{{"table":"stripe_accounts","column":"secret_key","row":"{owner}","value":"made-up"}},{{"table":"woo_accounts","column":"consumer_secret","row":"{owner}","value":"made-up"}}"#
        );
        let mut data: Value = serde_json::from_str(&text).unwrap();
        assert!(data["tables"]["stripe_links"].is_array());
        // Added as text, so the tables stay in the order they go back in.
        let had = data["secrets"].take();
        match had.as_array().map(Vec::len) {
            None => format!(r#"{},"secrets":[{secret}]}}"#, &text[..text.len() - 1]),
            Some(0) => text.replacen(r#""secrets":[]"#, &format!(r#""secrets":[{secret}]"#), 1),
            Some(_) => text.replacen(r#""secrets":["#, &format!(r#""secrets":[{secret},"#), 1),
        }
    });
    let edited = &files.iter().find(|(n, _)| n == "rollcall.json").unwrap().1;
    assert!(String::from_utf8_lossy(edited).contains("made-up"));
    let (status, body) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, customers) = call(&app, Method::GET, "/customers", None).await;
    assert_eq!(customers[0]["name"], "Robin", "{customers}");
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let (status, back) = call(&app, Method::GET, &path, None).await;
    assert_eq!((status, &back["total"]), (StatusCode::OK, &o["total"]));
    std::fs::remove_dir_all(backups).ok();
}

/// A backup read a row at a time that the database refuses part way (a
/// spool pointing at a filament that isn't there) changes nothing: the
/// rows already put in are taken back with the rest.
#[tokio::test]
async fn a_streamed_restore_that_fails_part_way_changes_nothing() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Galaxy Black", "#101010", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();
    // Changed since the backup.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "#ffffff", 750.0)),
    )
    .await;
    let before = snapshot(&app).await;

    let filament = spool["filament_id"].as_str().unwrap().to_string();
    let files = edit_data(&zip, |text| {
        let from = format!(r#""filament_id":"{filament}""#);
        assert!(text.contains(&from));
        text.replace(
            &from,
            r#""filament_id":"0190a000-0000-7000-8000-000000000000""#,
        )
    });
    let (status, body) = restore_upload(&app, &files).await;
    assert_ne!(status, StatusCode::OK, "{body}");
    assert_same(&before, &snapshot(&app).await);
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before dryers had their own list used an equipment item as
/// the dryer; restoring it moves that item into the dryers.
#[tokio::test]
async fn restoring_an_older_backup_moves_its_dryers() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let mut ids = Vec::new();
    for color in ["#00ff00", "#ff0000"] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool("Green", color, 800.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (status, item) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "kind": "Dryer", "name": "Sunlu S4" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    let item = item["id"].as_str().unwrap().to_string();
    let (status, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Other", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    let (status, body) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": ids, "dryer_id": dryer["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Made the way an older version made it: no dryers, the sessions in an
    // equipment item, no slots or dryer names, and no manifest.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            data["tables"].as_object_mut().unwrap().remove("dryers");
            for s in data["tables"]["drying_sessions"].as_array_mut().unwrap() {
                let s = s.as_object_mut().unwrap();
                s.remove("slot");
                s.remove("dryer_name");
                s.insert("dryer_id".into(), json!(item));
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let (_, list) = call(&app, Method::GET, "/dryers", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["id"], item.as_str());
    assert_eq!(list[0]["name"], "Sunlu S4");
    assert_eq!(list[0]["slots"], 2);
    let (_, equipment) = call(&app, Method::GET, "/equipment", None).await;
    assert!(!equipment.to_string().contains(&item), "{equipment}");
    std::fs::remove_dir_all(backups).ok();
}

/// A backup with a spool drying and no drying run (one set to Drying
/// through the API before every way into Drying started a run) gets a run
/// for it on restore, in no dryer. A spool with a
/// run keeps just that one. The new run dries as long as the filament says.
#[tokio::test]
async fn restoring_a_drying_spool_without_a_run_starts_one() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let mut ids = Vec::new();
    for color in ["#00ff00", "#ff0000"] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool("Green", color, 800.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    for id in &ids {
        let (status, body) = call(
            &app,
            Method::POST,
            "/spools/drying",
            Some(json!({ "spool_ids": [id], "planned_min": 240 })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // The first spool's run is left out, as an older version had none.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            data["tables"]["drying_sessions"]
                .as_array_mut()
                .unwrap()
                .retain(|s| s["spool_id"] != ids[0].as_str());
            (n, data.to_string().into_bytes())
        })
        .collect();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/admin/restore")
        .header("content-type", "application/zip")
        .body(Body::from(rezip(&files)))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    for (id, planned) in ids.iter().zip([json!(480), json!(240)]) {
        let (_, d) = call(&app, Method::GET, &format!("/spools/{id}/drying"), None).await;
        let runs = d["sessions"].as_array().unwrap();
        assert_eq!(runs.len(), 1, "{d}");
        assert!(runs[0]["ended_at"].is_null(), "{d}");
        assert!(runs[0]["dryer_id"].is_null(), "{d}");
        assert_eq!(runs[0]["planned_min"], planned, "{d}");
    }
    std::fs::remove_dir_all(backups).ok();
}

/// A backup reads every table as of one moment: what's written while it
/// reads isn't in one table and missing from another.
#[tokio::test]
async fn a_backup_reads_one_moment() {
    use rollcall::db::q;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let mut snapshot = pool.begin_snapshot().await.unwrap();
    // Its first read, where every database has settled on the moment.
    let users: i64 = snapshot
        .scalar(q("SELECT count(*) FROM users"))
        .await
        .unwrap();
    assert_eq!(users, 1);

    // A spool added meanwhile, with its filament and its first weight event.
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    for table in ["filaments", "spools", "spool_weight_events"] {
        let count = q(format!("SELECT count(*) FROM {table}"));
        let then: i64 = snapshot.scalar(count.clone()).await.unwrap();
        assert_eq!(then, 0, "{table} as the backup sees it");
        let now: i64 = pool.scalar(count).await.unwrap();
        assert_eq!(now, 1, "{table} as it is");
    }
    drop(snapshot);

    // And a whole backup made after it has all three.
    let (uploads, dir) = (test_upload_dir(), test_upload_dir());
    let file = rollcall::backup::create(&pool, &uploads, &dir)
        .await
        .unwrap();
    assert!(file.size_bytes > 0);
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// Every table and column of the live schema is in a backup, or is left
/// out on purpose (`backup::NOT_BACKED_UP`), so a column added by a
/// migration can't go missing from backups unnoticed. And the lists name
/// nothing the schema doesn't have.
#[tokio::test]
async fn backups_cover_the_schema() {
    use rollcall::backup::{NOT_BACKED_UP, TABLES};
    use rollcall::db::{Backend, q};
    use std::collections::BTreeSet;
    let pool = test_db().await;
    // The tables (not views) of this database and their columns. Generated
    // columns, which only back indexes, hold no data: the database works
    // them out again. (SQLite's table_info leaves them out itself.)
    let sql = match pool.backend() {
        Backend::Postgres => {
            "SELECT c.table_name::text, c.column_name::text FROM information_schema.columns c \
             JOIN information_schema.tables t \
               ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
             WHERE c.table_schema = current_schema() AND t.table_type = 'BASE TABLE' \
               AND c.is_generated = 'NEVER'"
        }
        Backend::MySql => {
            "SELECT CAST(c.table_name AS CHAR), CAST(c.column_name AS CHAR) \
             FROM information_schema.columns c \
             JOIN information_schema.tables t \
               ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
             WHERE c.table_schema = database() AND t.table_type = 'BASE TABLE' \
               AND coalesce(c.generation_expression, '') = ''"
        }
        Backend::Sqlite => {
            "SELECT m.name, p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p \
             WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite!_%' ESCAPE '!'"
        }
    };
    let live: Vec<(String, String)> = pool.all(q(sql)).await.unwrap();
    let live: BTreeSet<(String, String)> = live
        .into_iter()
        .map(|(t, c)| (t.to_lowercase(), c.to_lowercase()))
        .collect();
    assert!(live.len() > 100, "{live:?}");

    let listed: BTreeSet<(String, String)> = TABLES
        .iter()
        .flat_map(|t| t.columns.iter().map(|(c, _)| (t.name.into(), (*c).into())))
        .collect();
    // A whole table left out is `(table, "*")`; else one column of a table.
    let left_out = |table: &str, column: &str| {
        NOT_BACKED_UP
            .iter()
            .any(|(t, c)| *t == table && (*c == "*" || *c == column))
    };

    let missing: Vec<_> = live
        .iter()
        .filter(|(t, c)| !listed.contains(&(t.clone(), c.clone())) && !left_out(t, c))
        .collect();
    assert!(
        missing.is_empty(),
        "in the schema but not in backups: add them to TABLES in backup.rs, or to \
         NOT_BACKED_UP with the reason: {missing:?}"
    );
    let gone: Vec<_> = listed.iter().filter(|x| !live.contains(*x)).collect();
    assert!(gone.is_empty(), "in TABLES but not in the schema: {gone:?}");
    for (table, column) in NOT_BACKED_UP {
        let real = live
            .iter()
            .any(|(t, c)| t == table && (*column == "*" || c == column));
        assert!(
            real,
            "NOT_BACKED_UP names {table}.{column}, which isn't there"
        );
        let both = listed
            .iter()
            .any(|(t, c)| t == table && (*column == "*" || c == column));
        assert!(!both, "{table}.{column} is in TABLES and in NOT_BACKED_UP");
    }
}

/// Only the newest backups are kept.
#[tokio::test]
async fn backups_are_pruned() {
    let pool = test_db().await;
    let uploads = test_upload_dir();
    let dir = test_upload_dir();
    for _ in 0..3 {
        rollcall::backup::run_now(&pool, &uploads, &dir)
            .await
            .unwrap();
    }
    rollcall::backup::update_settings(
        &pool,
        &rollcall::backup::BackupSettings {
            enabled: true,
            interval_hours: 24,
            keep: 2,
            check_after: None,
            password_set: false,
            last_backup_at: None,
            last_error: None,
            last_error_at: None,
        },
    )
    .await
    .unwrap();
    rollcall::backup::run_now(&pool, &uploads, &dir)
        .await
        .unwrap();
    assert_eq!(rollcall::backup::list(&dir).await.unwrap().len(), 2);
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A backup from one database restores into another: here between the
/// server under test and SQLite, both ways.
#[tokio::test]
async fn backup_moves_between_databases() {
    let source = test_db().await;
    let sqlite_path =
        crate::run_dir().join(format!("rc_move_{}.db", uuid::Uuid::new_v4().simple()));
    let target = rollcall::db::connect(&format!("sqlite://{}", sqlite_path.display()))
        .await
        .unwrap();
    rollcall::db::migrate(&target).await.unwrap();

    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user(&source, "mover", &hash, false)
        .await
        .unwrap();
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token(
        &source,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&secret),
    )
    .await
    .unwrap();

    let uploads = test_upload_dir();
    let dir = test_upload_dir();
    let mut st = state(source.clone());
    st.uploads = Arc::new(uploads.clone());
    let a = with_token(st, &secret);
    let mut spool = new_spool("Galaxy Black", "#101010", 1000.0);
    spool["purchase_price"] = json!(19.99);
    let (_, s1) = call(&a, Method::POST, "/spools", Some(spool)).await;
    let id = s1["id"].as_str().unwrap();
    call(
        &a,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -12.5 })),
    )
    .await;
    call(
        &a,
        Method::POST,
        &format!("/spools/{id}/humidity"),
        Some(json!({ "humidity_pct": 41.5 })),
    )
    .await;
    let before = snapshot(&a).await;

    let file = rollcall::backup::create(&source, &uploads, &dir)
        .await
        .unwrap();
    rollcall::backup::restore(&target, &uploads, &dir.join(&file.name))
        .await
        .unwrap();
    let mut st = state(target.clone());
    st.uploads = Arc::new(uploads.clone());
    let b = with_token(st, &secret);
    assert_same(&snapshot(&b).await, &before);

    // And back again, over the original.
    call(&a, Method::DELETE, &format!("/spools/{id}"), None).await;
    let file = rollcall::backup::create(&target, &uploads, &dir)
        .await
        .unwrap();
    rollcall::backup::restore(&source, &uploads, &dir.join(&file.name))
        .await
        .unwrap();
    assert_eq!(snapshot(&a).await, before);

    target.close().await;
    std::fs::remove_file(sqlite_path).ok();
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// Every entry of a backup file, by name.
pub(crate) fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().to_string(), data)
        })
        .collect()
}

fn rezip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    zip_of(&refs)
}

/// A backup is checked by reading it back and loading it into a throwaway
/// database: the result is kept beside the file, a damaged or changed file
/// fails with the reason, and the live database is never touched.
#[tokio::test]
async fn a_backup_is_checked_without_touching_what_is_live() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;

    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Galaxy Black", "#101010", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let id = spool["id"].as_str().unwrap().to_string();
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR a photo for the check";
    let (status, _) = upload(&app, &[("spool_id", &id)], Some(("a.png", png))).await;
    assert_eq!(status, StatusCode::CREATED);
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -20 })),
    )
    .await;

    // A backup is checked as it is made, by default, and says so.
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["check"]["ok"], true, "{made}");
    assert_eq!(made["encrypted"], false);
    let name = made["name"].as_str().unwrap().to_string();
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["check_after"], true);
    let listed = &overview["backups"][0];
    assert_eq!(listed["check"]["ok"], true, "{overview}");
    assert!(listed["check"]["checked_at"].is_string());
    let detail = listed["check"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("loaded into an empty database") && detail.contains(", 1 file."),
        "{detail}"
    );
    // It carries its own list of what it holds.
    let bytes = std::fs::read(dir.join(&name)).unwrap();
    let files = unzip(&bytes);
    let manifest: Value = serde_json::from_slice(
        &files
            .iter()
            .find(|(n, _)| n == "manifest.json")
            .expect("a manifest")
            .1,
    )
    .unwrap();
    assert_eq!(manifest["tables"]["spools"], 1);
    assert_eq!(manifest["tables"]["users"], 1);
    assert_eq!(manifest["files"].as_object().unwrap().len(), 1);
    assert_eq!(manifest["data_sha256"].as_str().unwrap().len(), 64);

    // Checking by hand is a job; what is live stays exactly as it was.
    let before = snapshot(&app).await;
    let (status, job) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    assert_eq!(job["kind"], "backup_check");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["ok"], true);
    assert_same(&before, &snapshot(&app).await);
    let (status, _) = call(
        &app,
        Method::POST,
        "/admin/backups/rollcall-backup-20200101-000000.zip/check",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::POST, "/admin/backups/..%2Fx.zip/check", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Files that can't be restored fail, each with its reason.
    let check = |file: &'static str, bytes: Vec<u8>| {
        let (app, dir) = (app.clone(), dir.clone());
        async move {
            std::fs::write(dir.join(file), bytes).unwrap();
            let (status, job) = call(
                &app,
                Method::POST,
                &format!("/admin/backups/{file}/check"),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::ACCEPTED, "{job}");
            let job = job_done(&app, &job).await;
            assert_eq!(job["state"], "done", "{job}");
            job["result"].clone()
        }
    };
    let data_of = |files: &[(String, Vec<u8>)]| -> Value {
        serde_json::from_slice(&files.iter().find(|(n, _)| n == "rollcall.json").unwrap().1)
            .unwrap()
    };
    let with_data = |files: &[(String, Vec<u8>)], data: &Value| -> Vec<(String, Vec<u8>)> {
        files
            .iter()
            .map(|(n, d)| match n.as_str() {
                "rollcall.json" => (n.clone(), data.to_string().into_bytes()),
                _ => (n.clone(), d.clone()),
            })
            .collect()
    };
    // Cut short.
    let r = check(
        "rollcall-backup-20200101-000001.zip",
        bytes[..bytes.len() / 2].to_vec(),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["detail"].as_str().unwrap().contains("not a zip"), "{r}");
    // A row taken out: the data no longer matches the backup's own list.
    let mut data = data_of(&files);
    data["tables"]["spool_weight_events"]
        .as_array_mut()
        .unwrap()
        .pop();
    let r = check(
        "rollcall-backup-20200101-000002.zip",
        rezip(&with_data(&files, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"]
            .as_str()
            .unwrap()
            .contains("spool_weight_events has"),
        "{r}"
    );
    // The same number of rows, one changed: the checksum tells.
    let mut data = data_of(&files);
    data["tables"]["spools"][0]["notes"] = json!("changed afterwards");
    let r = check(
        "rollcall-backup-20200101-000003.zip",
        rezip(&with_data(&files, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["detail"].as_str().unwrap().contains("checksum"), "{r}");
    // A photo missing from the file.
    let without_photo: Vec<_> = files
        .iter()
        .filter(|(n, _)| !n.starts_with("photos/"))
        .cloned()
        .collect();
    let r = check("rollcall-backup-20200101-000004.zip", rezip(&without_photo)).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("not in the file"),
        "{r}"
    );
    // From an older version, with no list: what can be checked still is.
    // A spool that points at a filament that isn't there reads fine and
    // counts right, and only loading it shows that it can't be restored.
    let old_style: Vec<_> = files
        .iter()
        .filter(|(n, _)| n != "manifest.json")
        .cloned()
        .collect();
    let r = check("rollcall-backup-20200101-000005.zip", rezip(&old_style)).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("older version"),
        "{r}"
    );
    let mut data = data_of(&old_style);
    data["tables"]["spools"][0]["filament_id"] = json!(uuid::Uuid::new_v4().to_string());
    let r = check(
        "rollcall-backup-20200101-000006.zip",
        rezip(&with_data(&old_style, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"]
            .as_str()
            .unwrap()
            .contains("doesn't load into a database"),
        "{r}"
    );
    // A value that isn't what its column holds.
    let mut data = data_of(&old_style);
    data["tables"]["spools"][0]["initial_weight_g"] = json!("a lot");
    let r = check(
        "rollcall-backup-20200101-000007.zip",
        rezip(&with_data(&old_style, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("initial_weight_g"),
        "{r}"
    );

    // The list shows each file's last check, and none of this touched
    // what is live.
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    let checks: std::collections::BTreeMap<&str, bool> = overview["backups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap(),
                b["check"]["ok"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(checks.len(), 8);
    assert_eq!(checks.values().filter(|ok| **ok).count(), 2, "{checks:?}");
    assert_same(&before, &snapshot(&app).await);
    // Nothing is left in the temporary folder.
    let left: Vec<_> = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("rollcall-check-"))
        .collect();
    // (Other tests check backups at the same time; theirs come and go.)
    assert!(left.len() < 20, "{left:?}");

    // Deleting a backup forgets its check; turning the check off makes
    // backups without one.
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/admin/backups/rollcall-backup-20200101-000001.zip",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 30, "check_after": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["check_after"], false);
    // Left out, it stays as it is.
    let (_, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 30 })),
    )
    .await;
    assert_eq!(saved["check_after"], false);
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["check"], Value::Null);
    let checked: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM backup_checks"))
        .await
        .unwrap();
    assert_eq!(
        checked, 7,
        "the deleted file's check is gone, the new one has none"
    );

    // The files that are deleted to keep only the newest take their
    // checks with them.
    call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 1, "check_after": true })),
    )
    .await;
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["backups"].as_array().unwrap().len(), 1, "keep 1");
    assert_eq!(overview["backups"][0]["check"]["ok"], true);
    assert_eq!(overview["settings"]["last_error"], Value::Null);
    let checked: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM backup_checks"))
        .await
        .unwrap();
    assert_eq!(checked, 1);
    let good = overview["backups"][0]["name"].as_str().unwrap().to_string();

    // A backup that can't be restored (here a photo's row names a file no
    // restore would take) is made, fails its check, and is told as failed.
    // The newest backup that can be restored stays, however many are kept.
    pool.run(
        rollcall::db::q(
            "INSERT INTO photos (id, spool_id, file_name, content_type, size_bytes, \
             original_name, created_at) VALUES ($1, $2, $3, 'image/png', 3, 'x.png', $4)",
        )
        .bind(rollcall::db::new_id())
        .bind(id.parse::<uuid::Uuid>().unwrap())
        .bind("../not a photo.png")
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    for round in 1..=2 {
        let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{job}");
        let job = job_done(&app, &job).await;
        assert_eq!(job["state"], "failed", "{job}");
        let why = job["error"].as_str().unwrap();
        assert!(
            why.contains("didn't pass its check") && why.contains("unexpected file name"),
            "{why}"
        );
        let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
        let list = overview["backups"].as_array().unwrap();
        assert_eq!(
            list.len(),
            2,
            "round {round}: the good one and the newest: {overview}"
        );
        assert_eq!(list[0]["check"]["ok"], false);
        assert_eq!(
            (&list[1]["name"], &list[1]["check"]["ok"]),
            (&json!(good), &json!(true))
        );
        assert!(
            overview["settings"]["last_error"]
                .as_str()
                .unwrap()
                .contains("didn't pass its check"),
            "{overview}"
        );
    }

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A small S3-compatible server for tests. It checks each request's
/// Signature Version 4 itself, from the request as it arrived, and keeps
/// the objects in memory.
mod fake_s3 {
    use axum::{
        Router,
        body::Bytes,
        extract::State,
        http::{HeaderMap, Method, StatusCode, Uri},
        response::{IntoResponse, Response},
    };
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    pub struct Store {
        pub objects: BTreeMap<String, Vec<u8>>,
        /// Why requests were refused.
        pub refused: Vec<String>,
        pub puts: usize,
        pub deletes: usize,
        pub lists: usize,
    }

    #[derive(Clone)]
    struct Server {
        access: String,
        secret: String,
        region: String,
        bucket: String,
        host: String,
        store: Arc<Mutex<Store>>,
    }

    /// Starts one that knows these keys, and returns its address.
    pub async fn start(
        access: &str,
        secret: &str,
        region: &str,
        bucket: &str,
    ) -> (String, Arc<Mutex<Store>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let store: Arc<Mutex<Store>> = Default::default();
        let server = Server {
            access: access.into(),
            secret: secret.into(),
            region: region.into(),
            bucket: bucket.into(),
            host: addr.to_string(),
            store: store.clone(),
        };
        let app = Router::new()
            .fallback(handle)
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(server);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), store)
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn hmac(key: &[u8], data: &str) -> Vec<u8> {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
        ring::hmac::sign(&key, data.as_bytes()).as_ref().to_vec()
    }

    fn decode(s: &str) -> String {
        let raw = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'%' {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(raw[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn encode(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }

    fn error(status: StatusCode, code: &str, message: &str) -> Response {
        (
            status,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{code}</Code>\
                 <Message>{message}</Message><RequestId>1</RequestId></Error>"
            ),
        )
            .into_response()
    }

    /// The signature this request must carry, worked out from what arrived.
    fn expected(
        s: &Server,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
    ) -> Result<String, String> {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .ok_or("no Authorization")?;
        let rest = auth
            .strip_prefix("AWS4-HMAC-SHA256 ")
            .ok_or("not AWS4-HMAC-SHA256")?;
        let part = |name: &str| {
            rest.split(", ")
                .find_map(|p| p.strip_prefix(name))
                .ok_or(format!("no {name}"))
        };
        let (credential, signed, given) = (
            part("Credential=")?,
            part("SignedHeaders=")?,
            part("Signature=")?,
        );
        let stamp = headers
            .get("x-amz-date")
            .and_then(|v| v.to_str().ok())
            .ok_or("no x-amz-date")?;
        let scope = format!("{}/{}/s3/aws4_request", &stamp[..8], s.region);
        if credential != format!("{}/{scope}", s.access) {
            return Err(format!("credential {credential}"));
        }
        let at = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ")
            .map_err(|e| e.to_string())?
            .and_utc();
        if (chrono::Utc::now() - at).num_minutes().abs() > 15 {
            return Err("the request's time is too far off".into());
        }
        for needed in ["host", "x-amz-content-sha256", "x-amz-date"] {
            if !signed.split(';').any(|h| h == needed) {
                return Err(format!("{needed} isn't signed"));
            }
        }
        if headers.get("host").and_then(|v| v.to_str().ok()) != Some(s.host.as_str()) {
            return Err("the Host header isn't this server's".into());
        }
        let mut query: Vec<(String, String)> = uri
            .query()
            .unwrap_or("")
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (encode(&decode(k)), encode(&decode(v)))
            })
            .collect();
        query.sort();
        let query: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut canonical_headers = String::new();
        for name in signed.split(';') {
            let value = headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .ok_or(format!("signed header {name} wasn't sent"))?;
            canonical_headers.push_str(&format!("{name}:{}\n", value.trim()));
        }
        let payload = headers
            .get("x-amz-content-sha256")
            .and_then(|v| v.to_str().ok())
            .ok_or("no x-amz-content-sha256")?;
        let request = format!(
            "{method}\n{}\n{}\n{canonical_headers}\n{signed}\n{payload}",
            uri.path(),
            query.join("&")
        );
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
            hex(&Sha256::digest(request.as_bytes()))
        );
        let mut key = hmac(format!("AWS4{}", s.secret).as_bytes(), &stamp[..8]);
        for step in [s.region.as_str(), "s3", "aws4_request"] {
            key = hmac(&key, step);
        }
        let want = hex(&hmac(&key, &to_sign));
        if want != given {
            return Err("SignatureDoesNotMatch".into());
        }
        Ok(payload.to_string())
    }

    async fn handle(
        State(s): State<Server>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let refuse = |why: String| {
            s.store.lock().unwrap().refused.push(why.clone());
            if why == "SignatureDoesNotMatch" {
                error(
                    StatusCode::FORBIDDEN,
                    "SignatureDoesNotMatch",
                    "The request signature we calculated does not match the signature you provided.",
                )
            } else {
                error(StatusCode::FORBIDDEN, "AccessDenied", &why)
            }
        };
        let payload = match expected(&s, &method, &uri, &headers) {
            Ok(p) => p,
            Err(why) => return refuse(why),
        };
        if payload != hex(&Sha256::digest(&body)) {
            return refuse("what was sent isn't what was signed".into());
        }
        let path = decode(uri.path());
        let (bucket, key) = match path.trim_start_matches('/').split_once('/') {
            Some((b, k)) => (b.to_string(), k.to_string()),
            None => (path.trim_start_matches('/').to_string(), String::new()),
        };
        if bucket != s.bucket {
            return error(
                StatusCode::NOT_FOUND,
                "NoSuchBucket",
                "The specified bucket does not exist",
            );
        }
        let mut store = s.store.lock().unwrap();
        match method {
            Method::PUT if !key.is_empty() => {
                // Sent with its length, not in pieces of unknown size.
                let length = headers
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<usize>().ok());
                if length != Some(body.len()) || headers.contains_key("transfer-encoding") {
                    drop(store);
                    return refuse("a PUT needs its Content-Length".into());
                }
                store.puts += 1;
                store.objects.insert(key, body.to_vec());
                StatusCode::OK.into_response()
            }
            Method::DELETE if !key.is_empty() => {
                store.deletes += 1;
                store.objects.remove(&key);
                StatusCode::NO_CONTENT.into_response()
            }
            Method::GET if key.is_empty() => {
                store.lists += 1;
                let param = |name: &str| {
                    uri.query().unwrap_or("").split('&').find_map(|p| {
                        let (k, v) = p.split_once('=')?;
                        (k == name).then(|| decode(v))
                    })
                };
                if param("list-type").as_deref() != Some("2") {
                    return error(StatusCode::BAD_REQUEST, "InvalidArgument", "list-type");
                }
                let prefix = param("prefix").unwrap_or_default();
                // Two to a page, so a listing takes several requests. The
                // token has the characters a real one has.
                let after =
                    param("continuation-token").map(|t| t.trim_start_matches("t+/=").to_string());
                let keys: Vec<&String> = store
                    .objects
                    .keys()
                    .filter(|k| k.starts_with(&prefix))
                    .filter(|k| after.as_ref().is_none_or(|a| *k > a))
                    .collect();
                let page: Vec<&String> = keys.iter().take(2).copied().collect();
                let more = keys.len() > page.len();
                let mut xml = String::from(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
                );
                xml.push_str(&format!(
                    "<Name>{}</Name><Prefix>{prefix}</Prefix><KeyCount>{}</KeyCount>\
                     <MaxKeys>2</MaxKeys><IsTruncated>{more}</IsTruncated>",
                    s.bucket,
                    page.len()
                ));
                for k in &page {
                    xml.push_str(&format!(
                        "<Contents><Key>{}</Key><Size>{}</Size></Contents>",
                        k.replace('&', "&amp;"),
                        store.objects[*k].len()
                    ));
                }
                if more {
                    xml.push_str(&format!(
                        "<NextContinuationToken>t+/={}</NextContinuationToken>",
                        page.last().unwrap()
                    ));
                }
                xml.push_str("</ListBucketResult>");
                (StatusCode::OK, xml).into_response()
            }
            _ => error(StatusCode::METHOD_NOT_ALLOWED, "MethodNotAllowed", "no"),
        }
    }
}

/// After a backup is written it is copied to S3-compatible storage, each
/// request signed, and only the newest are kept there too.
#[tokio::test]
async fn backups_are_copied_to_s3_compatible_storage() {
    const ACCESS: &str = "AKIAROLLCALLTEST0001";
    const SECRET: &str = "s3cr3t/Key+With=Signs/0123456789abcdefgh";
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;
    let (endpoint, store) = fake_s3::start(ACCESS, SECRET, "eu-test-1", "attic").await;
    // Other things in the bucket, which are none of Rollcall's business.
    {
        let mut s = store.lock().unwrap();
        for key in [
            "rollcall/notes & plans.txt",
            "rollcall-backup-20200101-000000.zip",
            "other/rollcall-backup-20200101-000000.zip",
            "rollcall/older/rollcall-backup-20200101-000000.zip",
        ] {
            s.objects.insert(key.into(), b"not ours".to_vec());
        }
    }
    let remote = |more: Value| {
        let mut body = json!({
            "enabled": true, "endpoint": endpoint, "region": "eu-test-1", "bucket": "attic",
            "prefix": "/rollcall/", "access_key": ACCESS, "path_style": true,
        });
        for (k, v) in more.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    };
    let backups_there = || {
        let s = store.lock().unwrap();
        s.objects
            .keys()
            .filter(|k| k.starts_with("rollcall/rollcall-backup-"))
            .map(|k| k.trim_start_matches("rollcall/").to_string())
            .collect::<Vec<_>>()
    };

    // Nothing is set up at first, and half a setup isn't turned on.
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["enabled"], false);
    assert_eq!(overview["remote"]["secret_key_set"], false);
    let (status, e) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({}))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("the secret key")
    );
    for bad in [
        json!({ "endpoint": "s3.example.com", "secret_key": SECRET }),
        json!({ "endpoint": "ftp://s3.example.com", "secret_key": SECRET }),
        json!({ "endpoint": "https://user:pw@s3.example.com", "secret_key": SECRET }),
        json!({ "bucket": "has space", "secret_key": SECRET }),
        json!({ "prefix": "a/../b", "secret_key": SECRET }),
        json!({ "region": "eu west", "secret_key": SECRET }),
    ] {
        let (status, e) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(remote(bad.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": SECRET }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["secret_key_set"], true);
    assert_eq!(saved["prefix"], "rollcall");
    assert!(!saved.to_string().contains(SECRET), "never given back");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert!(!overview.to_string().contains(SECRET));
    assert_eq!(overview["remote"]["access_key"], ACCESS);

    // Trying it out lists what is there.
    let (status, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::OK, "{tried}");
    assert_eq!(tried["backups"], 0);

    // Each backup is copied as it is made; with "keep 2", the third
    // pushes the first out, here and there.
    call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 2 })),
    )
    .await;
    let mut names = Vec::new();
    for _ in 0..3 {
        let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        names.push(made["name"].as_str().unwrap().to_string());
    }
    let mut there = backups_there();
    there.sort_by_key(|n| names.iter().position(|x| x == n));
    assert_eq!(there, names[1..], "the two newest");
    {
        let s = store.lock().unwrap();
        assert_eq!(s.refused, Vec::<String>::new());
        assert_eq!((s.puts, s.deletes), (3, 1));
        for name in &names[1..] {
            assert_eq!(
                s.objects[&format!("rollcall/{name}")],
                std::fs::read(dir.join(name)).unwrap(),
                "byte for byte"
            );
        }
        assert_eq!(
            s.objects.len(),
            4 + 2,
            "the rest of the bucket is left alone"
        );
    }
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["last_name"], names[2].as_str());
    assert!(overview["remote"]["last_at"].is_string());
    assert_eq!(overview["remote"]["last_error"], Value::Null);
    assert_eq!(overview["backups"].as_array().unwrap().len(), 2);

    // Saving without the secret key keeps it.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({}))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(tried["backups"], 2, "{tried}");

    // A wrong key: the backup is made, the copy fails, and both the job
    // and the page say why, in the storage's own words.
    call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": "not the secret key" }))),
    )
    .await;
    let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("SignatureDoesNotMatch"),
        "{e}"
    );
    let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    assert_eq!(job["kind"], "backup");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "failed", "{job}");
    let why = job["error"].as_str().unwrap();
    assert!(
        why.contains("copying it to the remote storage failed")
            && why.contains("SignatureDoesNotMatch"),
        "{why}"
    );
    assert!(!why.contains("not the secret key"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert!(
        overview["remote"]["last_error"]
            .as_str()
            .unwrap()
            .contains("SignatureDoesNotMatch"),
        "{overview}"
    );
    assert!(overview["remote"]["last_error_at"].is_string());
    assert_eq!(
        overview["remote"]["last_name"],
        names[2].as_str(),
        "the last that worked"
    );
    assert!(
        overview["settings"]["last_error"]
            .as_str()
            .unwrap()
            .contains("remote storage"),
        "what the backup_failed notification tells: {overview}"
    );
    assert_eq!(backups_there().len(), 2, "nothing new there");
    assert_eq!(
        overview["backups"].as_array().unwrap().len(),
        2,
        "but made here"
    );

    // With the right key again, a backup in the background copies, and
    // the failure is cleared.
    call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": SECRET }))),
    )
    .await;
    let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
    let newest = job["result"]["name"].as_str().unwrap().to_string();
    assert_eq!(job["result"]["check"]["ok"], true);
    assert!(backups_there().contains(&newest));
    assert_eq!(backups_there().len(), 2);
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["last_error"], Value::Null);
    assert_eq!(overview["remote"]["last_name"], newest.as_str());
    assert_eq!(overview["settings"]["last_error"], Value::Null);
    let (_, jobs) = call(&app, Method::GET, "/jobs?kind=backup", None).await;
    assert_eq!(jobs.as_array().unwrap().len(), 2);

    // A bucket that isn't there is said plainly.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "bucket": "cellar" }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("NoSuchBucket"),
        "{e}"
    );
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(
        overview["remote"]["last_name"],
        Value::Null,
        "another place starts clean"
    );

    // Turned off, backups stay here.
    let puts = store.lock().unwrap().puts;
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "enabled": false }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(store.lock().unwrap().puts, puts);

    // The secret key is a saved secret: with SECRET_KEY set it is stored
    // encrypted, and a key that can't read it stops the copy with a reason.
    use rollcall::secrets::{self, Key};
    secrets::scoped(Some(Key::raw(&[9; 32])), None, async {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(remote(json!({ "secret_key": SECRET }))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let stored: String = pool
            .scalar(rollcall::db::q(
                "SELECT backup_remote_secret_key FROM app_settings",
            ))
            .await
            .unwrap();
        assert!(stored.starts_with("enc:v1:"), "{stored}");
        let (status, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::OK, "{tried}");
    })
    .await;
    secrets::scoped(Some(Key::raw(&[1; 32])), None, async {
        let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("SECRET_KEY"),
            "{e}"
        );
    })
    .await;

    // Only an admin sets any of this.
    let (member, member_id) = as_user(&pool, "member").await;
    call(
        &app,
        Method::PUT,
        &format!("/users/{member_id}"),
        Some(json!({ "role": "member" })),
    )
    .await;
    for (method, path) in [
        (Method::PUT, "/admin/backups/remote"),
        (Method::POST, "/admin/backups/remote/test"),
        (Method::PUT, "/admin/backups/password"),
        (Method::POST, "/admin/backups/x.zip/check"),
    ] {
        let (status, _) = call(&member, method.clone(), path, Some(json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    std::fs::remove_dir_all(dir).ok();
}

async fn restore_with_password(
    app: &Router,
    uri: &str,
    password: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(Method::POST).uri(uri);
    if let Some(p) = password {
        req = req.header("x-backup-password", p);
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// With a backup password, the whole file is encrypted: it restores with
/// the password and not without, and a wrong one is told plainly.
#[tokio::test]
async fn backups_are_protected_with_a_password() {
    use rollcall::db::q;
    // With letters outside ASCII, a space and a percent sign.
    const PASSWORD: &str = "café au lait 100%";
    const ENCODED: &str = "caf%C3%A9%20au%20lait%20100%25";
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Signal Red", "#c81e1e", 1000.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    // Photos are stored in a backup as they are, so this shows in a plain one.
    let marker: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR SEE-THIS-IN-THE-CLEAR";
    let (status, _) = upload(&app, &[("spool_id", &id)], Some(("a.png", marker))).await;
    assert_eq!(status, StatusCode::CREATED);
    let holds = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).any(|w| w == what);

    // Without a password a backup is a plain zip.
    let (_, plain) = call(&app, Method::POST, "/admin/backups", None).await;
    let plain_name = plain["name"].as_str().unwrap().to_string();
    assert!(plain_name.ends_with(".zip"));
    let plain_bytes = std::fs::read(dir.join(&plain_name)).unwrap();
    assert!(plain_bytes.starts_with(b"PK"));
    assert!(holds(&plain_bytes, b"SEE-THIS-IN-THE-CLEAR"));

    // A password has a least length, and is never given back.
    let (status, e) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": "short" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["password_set"], true);
    assert!(!saved.to_string().contains("lait"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    assert!(!overview.to_string().contains("lait"));

    // Now a backup is encrypted, whole: no zip, nothing readable, and it
    // still passes its check, which reads it with the saved password.
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let name = made["name"].as_str().unwrap().to_string();
    assert!(name.ends_with(".zip.enc"), "{name}");
    assert_eq!(made["encrypted"], true);
    assert_eq!(made["check"]["ok"], true, "{made}");
    let bytes = std::fs::read(dir.join(&name)).unwrap();
    assert!(bytes.starts_with(b"RCBKENC1"));
    assert!(!holds(&bytes, b"PK\x03\x04"));
    assert!(!holds(&bytes, b"SEE-THIS-IN-THE-CLEAR"));
    assert!(!holds(&bytes, b"rollcall.json"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    let listed = overview["backups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name.as_str())
        .unwrap();
    assert_eq!(
        (&listed["encrypted"], &listed["check"]["ok"]),
        (&json!(true), &json!(true))
    );
    let (status, headers, served) = get_bytes(&app, &format!("/admin/backups/{name}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(served, bytes);

    // Something changes, then the backup is restored: from the list the
    // saved password opens it without asking.
    let before = snapshot(&app).await;
    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["spools"], 1);
    assert_same(&before, &snapshot(&app).await);

    // With the password removed, new backups are plain again and the
    // protected one asks for its password.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": "" })),
    )
    .await;
    assert_eq!(
        (status, &saved["password_set"]),
        (StatusCode::OK, &json!(false))
    );
    let uri = format!("/admin/backups/{name}/restore");
    let (status, e) = restore_with_password(&app, &uri, None, Vec::new()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["error"]["code"], "backup_password");
    assert_eq!(e["wrong"], false);
    let (status, e) =
        restore_with_password(&app, &uri, Some("not%20it%20at%20all"), Vec::new()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(
        (&e["error"]["code"], &e["wrong"]),
        (&json!("backup_password"), &json!(true))
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("isn't this backup's password")
    );
    // The check asks the same way, before a job is started.
    let (status, e) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["error"]["code"], "backup_password");
    let (status, job) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let job = job_done(&app, &job).await;
    assert_eq!(job["result"]["ok"], true, "{job}");
    // Nothing was changed by the refused restores.
    assert_same(&before, &snapshot(&app).await);

    // Uploaded from a computer, with its password: it restores, and the
    // server protects its backups with that password from then on.
    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    let (status, e) = restore_with_password(&app, "/admin/restore", None, bytes.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    let (status, restored) =
        restore_with_password(&app, "/admin/restore", Some(ENCODED), bytes.clone()).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_same(&before, &snapshot(&app).await);
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    let (_, again) = call(&app, Method::POST, "/admin/backups", None).await;
    assert!(
        again["name"].as_str().unwrap().ends_with(".zip.enc"),
        "{again}"
    );

    // Restoring the backup from before there was a password doesn't turn
    // protection off: the server keeps the password it had.
    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{plain_name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    let (_, again) = call(&app, Method::POST, "/admin/backups", None).await;
    assert!(
        again["name"].as_str().unwrap().ends_with(".zip.enc"),
        "{again}"
    );

    // A protected file that was cut short or changed is refused as damaged.
    let (status, e) = restore_with_password(
        &app,
        "/admin/restore",
        Some(ENCODED),
        bytes[..bytes.len() - 100].to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let mut flipped = bytes.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0x40;
    let (status, e) = restore_with_password(&app, "/admin/restore", Some(ENCODED), flipped).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("damaged"),
        "{e}"
    );
    assert_same(&before, &snapshot(&app).await);

    // The password is a saved secret. With SECRET_KEY it is stored
    // encrypted, and with a key that can't read it no backup is written
    // at all, rather than one without protection.
    use rollcall::secrets::{self, Key};
    secrets::scoped(Some(Key::raw(&[5; 32])), None, async {
        call(
            &app,
            Method::PUT,
            "/admin/backups/password",
            Some(json!({ "password": PASSWORD })),
        )
        .await;
        let stored: String = pool
            .scalar(q("SELECT backup_password FROM app_settings"))
            .await
            .unwrap();
        assert!(stored.starts_with("enc:v1:"), "{stored}");
    })
    .await;
    let count = || rollcall::backup::list(&dir);
    let had = count().await.unwrap().len();
    let other_key = secrets::scoped(Some(Key::raw(&[6; 32])), None, async {
        rollcall::backup::run_now(&pool, &uploads, &dir).await
    })
    .await;
    let why = format!("{:#}", other_key.unwrap_err());
    assert!(why.contains("backup password can't be read"), "{why}");
    assert_eq!(count().await.unwrap().len(), had);

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A printer's maintenance tasks and log come back from a backup, and a
/// backup from before there were any restores with none.
#[tokio::test]
async fn maintenance_is_backed_up_and_older_backups_have_none() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C" })),
    )
    .await;
    let x1 = x1["id"].as_str().unwrap().to_string();
    let (status, task) = call(
        &app,
        Method::POST,
        &format!("/printers/{x1}/maintenance/tasks"),
        Some(json!({ "name": "Lubricate the Z rods", "every_hours": 200, "every_days": 90 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{task}");
    let tid = task["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/maintenance/tasks/{tid}/done"),
        Some(json!({ "note": "Super lube" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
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
    call(
        &app,
        Method::POST,
        &format!("/equipment/{nozzle}/wear/reset"),
        None,
    )
    .await;
    let log_path = format!("/printers/{x1}/maintenance/log");
    let (_, before) = call(&app, Method::GET, &log_path, None).await;
    assert_eq!(before.as_array().unwrap().len(), 2, "{before}");

    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Taken away, then back from the backup.
    call(
        &app,
        Method::DELETE,
        &format!("/printers/{x1}/maintenance/tasks/{tid}"),
        None,
    )
    .await;
    let (status, body) = restore_upload(&app, &unzip(&zip)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, tasks) = call(&app, Method::GET, "/maintenance/tasks", None).await;
    assert_eq!(tasks[0]["id"], tid.as_str(), "{tasks}");
    assert_eq!(tasks[0]["every_days"], 90);
    assert!(tasks[0]["last_done_at"].is_string());
    let (_, after) = call(&app, Method::GET, &log_path, None).await;
    assert_eq!(after, before);

    // Made the way an older version made it: no maintenance tables.
    let older: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            let tables = data["tables"].as_object_mut().unwrap();
            assert!(tables.remove("maintenance_tasks").is_some());
            assert!(tables.remove("maintenance_log").is_some());
            (n, data.to_string().into_bytes())
        })
        .collect();
    let (status, body) = restore_upload(&app, &older).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, tasks) = call(&app, Method::GET, "/maintenance/tasks", None).await;
    assert_eq!(tasks, json!([]));
    let (status, log) = call(&app, Method::GET, &log_path, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(log, json!([]));
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before every account had a Shelf gives each account one
/// when it's restored, without waiting for a restart.
#[tokio::test]
async fn restoring_an_older_backup_makes_the_shelves() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.uploads = Arc::new(test_upload_dir());
    st.backups = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    pool.run(rollcall::db::q("DELETE FROM locations"))
        .await
        .unwrap();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["is_shelf"], true);
}

/// What the humidity thinning has done so far isn't in a backup, and a
/// restore forgets it here: the next clean-up goes through all the
/// restored readings.
#[tokio::test]
async fn a_restore_forgets_how_far_humidity_was_thinned() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.uploads = Arc::new(test_upload_dir());
    st.backups = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let marked = rollcall::db::now() - chrono::Duration::days(1);
    let set = rollcall::db::q(
        "UPDATE app_settings SET humidity_thinned_before = $1, humidity_thinned_at = $1",
    )
    .bind(marked);
    pool.run(set).await.unwrap();
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (before, at): (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = pool
        .one(rollcall::db::q(
            "SELECT humidity_thinned_before, humidity_thinned_at FROM app_settings",
        ))
        .await
        .unwrap();
    // Forgotten: the time it was forgotten stays, so a clean-up that read
    // the old mark doesn't save over it.
    assert_eq!(before, None);
    assert!(at.is_some_and(|at| at > marked), "{at:?}");
}

/// A backup asked for while a restore or the daily clean-up runs says it's
/// waiting, then goes ahead once that's done.
#[tokio::test]
async fn a_backup_says_it_is_waiting_for_the_clean_up() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.uploads = Arc::new(test_upload_dir());
    st.backups = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let busy = rollcall::backup::exclusive().await;
    let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let id = job["id"].as_str().unwrap().to_string();
    let mut seen = Value::Null;
    for _ in 0..200 {
        let (_, j) = call(&app, Method::GET, &format!("/jobs/{id}"), None).await;
        if j["message"].is_string() {
            seen = j;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(seen["state"], "running", "{seen}");
    assert_eq!(
        seen["message"],
        "Waiting for a restore or the daily clean-up to finish"
    );
    drop(busy);
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
}

/// Typed exchange rates come back from a backup. One made before Rollcall
/// had exchange rates leaves the rates here as they are.
#[tokio::test]
async fn exchange_rates_are_backed_up_and_older_backups_keep_them() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let set = async |body: Value| {
        let (status, r) = call(&app, Method::PUT, "/exchange-rates", Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        r
    };
    set(json!({ "manual": { "USD": 1.25 } })).await;
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let zip = std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap();

    // Changed, then back from the backup.
    set(json!({ "manual": { "USD": 2, "GBP": 0.8 } })).await;
    let (status, body) = restore_upload(&app, &unzip(&zip)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, r) = call(&app, Method::GET, "/exchange-rates", None).await;
    assert_eq!(r["rates"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["rates"][0]["manual"], 1.25, "{r}");

    // Made the way an older version made it: no exchange rates.
    set(json!({ "manual": { "GBP": 0.8 } })).await;
    let older: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            let tables = data["tables"].as_object_mut().unwrap();
            assert!(tables.remove("exchange_rates").is_some());
            (n, data.to_string().into_bytes())
        })
        .collect();
    let (status, body) = restore_upload(&app, &older).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, r) = call(&app, Method::GET, "/exchange-rates", None).await;
    let kept: Vec<&str> = r["rates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["currency"].as_str().unwrap())
        .collect();
    assert_eq!(kept, ["GBP", "USD"], "{r}");
    std::fs::remove_dir_all(backups).ok();
}

/// An amount in a backup, which keeps decimals as text.
fn amount(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

/// A backup's data as JSON: its `tables`, keyed by table.
fn tables_of(zip: &[u8]) -> Value {
    let (_, d) = unzip(zip)
        .into_iter()
        .find(|(n, _)| n == "rollcall.json")
        .unwrap();
    serde_json::from_slice::<Value>(&d).unwrap()["tables"].clone()
}

/// Makes a backup: the zip's bytes.
pub(crate) async fn backup_zip(app: &Router, backups: &std::path::Path) -> Vec<u8> {
    let (status, file) = call(app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    std::fs::read(backups.join(file["name"].as_str().unwrap())).unwrap()
}

/// Saved tax rates, an order's copy of one, and the tax on its items come
/// back from a backup as they were.
#[tokio::test]
async fn tax_is_backed_up_and_restored() {
    use rollcall::db::q;
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(
            json!({ "items": [{ "description": "Clip", "quantity": 3, "unit_price": 12 }],
                     "discount": 3.6, "shipping": 3.95 }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let oid: uuid::Uuid = order["id"].as_str().unwrap().parse().unwrap();

    // A new order's tax is typed, by the seller, with its items taxable.
    let before = tables_of(&backup_zip(&app, &backups).await);
    let o = &before["orders"][0];
    assert_eq!(o["tax_mode"], "manual", "{o}");
    assert_eq!(o["tax_collected_by"], "seller", "{o}");
    assert_eq!(amount(&o["tax_included"]), Some(0.0), "{o}");
    assert_eq!(before["order_items"][0]["taxable"], true);
    assert_eq!(before["tax_rates"], json!([]));

    // A saved rate in two parts, and the order worked out with a copy of it.
    let (rate, part1, part2, line) = (
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
        uuid::Uuid::now_v7(),
    );
    let now = rollcall::db::now();
    let day = now.date_naive();
    pool.run(
        q(
            "INSERT INTO tax_rates (id, owner_id, name, label, country, region, postal_prefixes, \
           is_home, prices_include, shipping_taxed, round_each, checked_on, sort_order, \
           created_at, updated_at) \
           SELECT $1, owner_id, 'UK VAT', 'VAT', 'GB', NULL, 'BS1, BS2', $2, $2, $2, $3, $4, 0, \
           $5, $5 FROM orders WHERE id = $6",
        )
        .bind(rate)
        .bind(true)
        .bind(false)
        .bind(day)
        .bind(now)
        .bind(oid),
    )
    .await
    .unwrap();
    for (id, name, pct, n) in [(part1, "Standard", "17.5", 0), (part2, "Extra", "2.5", 1)] {
        pool.run(
            q(
                "INSERT INTO tax_rate_parts (id, tax_rate_id, name, rate, sort_order) \
               VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(id)
            .bind(rate)
            .bind(name)
            .bind(pct.parse::<rust_decimal::Decimal>().unwrap())
            .bind(n),
        )
        .await
        .unwrap();
    }
    pool.run(
        q(
            "INSERT INTO order_tax (order_id, tax_rate_id, name, label, rate_source, \
           prices_include, shipping_taxed, round_each, country, postal_code, shipping_net, \
           shipping_tax, customer_tax_id, seller_tax_id, changed_by_hand, calculation_version, \
           created_at, updated_at) \
           VALUES ($1, $2, 'UK VAT', 'VAT', 'saved', $3, $3, $4, 'GB', 'BS1 4DJ', $5, $6, \
           'GB123', 'GB999', $4, 1, $7, $7)",
        )
        .bind(oid)
        .bind(rate)
        .bind(true)
        .bind(false)
        .bind("3.95".parse::<rust_decimal::Decimal>().unwrap())
        .bind("0.66".parse::<rust_decimal::Decimal>().unwrap())
        .bind(now),
    )
    .await
    .unwrap();
    pool.run(
        q(
            "INSERT INTO order_taxes (id, order_id, name, rate, taxable_amount, tax_amount, \
           sort_order) VALUES ($1, $2, 'VAT', $3, $4, $5, 0)",
        )
        .bind(line)
        .bind(oid)
        .bind("20".parse::<rust_decimal::Decimal>().unwrap())
        .bind("36.35".parse::<rust_decimal::Decimal>().unwrap())
        .bind("6.06".parse::<rust_decimal::Decimal>().unwrap()),
    )
    .await
    .unwrap();
    pool.run(
        q("UPDATE orders SET tax_mode = 'rate', tax_included = $2, \
           tax_collected_by = 'marketplace' WHERE id = $1")
        .bind(oid)
        .bind("6.06".parse::<rust_decimal::Decimal>().unwrap()),
    )
    .await
    .unwrap();
    pool.run(
        q(
            "UPDATE order_items SET taxable = $2, discount_share = $3, tax_amount = $4 \
           WHERE order_id = $1",
        )
        .bind(oid)
        .bind(false)
        .bind("3.60".parse::<rust_decimal::Decimal>().unwrap())
        .bind("5.40".parse::<rust_decimal::Decimal>().unwrap()),
    )
    .await
    .unwrap();
    pool.run(
        q(
            "UPDATE user_settings SET tax_enabled = $1, tax_country = 'GB', \
           tax_id_label = 'VAT number', tax_id = 'GB999'",
        )
        .bind(true),
    )
    .await
    .unwrap();

    let zip = backup_zip(&app, &backups).await;
    let saved = tables_of(&zip);
    assert_eq!(
        saved["tax_rate_parts"].as_array().unwrap().len(),
        2,
        "{saved}"
    );

    // Changed after the backup, then restored.
    pool.run(q("DELETE FROM tax_rate_parts")).await.unwrap();
    pool.run(q("UPDATE orders SET tax_mode = 'manual'"))
        .await
        .unwrap();
    let files = edit_data(&zip, |text| text);
    let (status, answer) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let back = tables_of(&backup_zip(&app, &backups).await);
    for table in [
        "tax_rates",
        "tax_rate_parts",
        "order_tax",
        "order_taxes",
        "orders",
        "order_items",
        "user_settings",
    ] {
        assert_same(&saved[table], &back[table]);
    }
    assert_eq!(back["orders"][0]["tax_mode"], "rate");
    assert_eq!(back["order_tax"][0]["seller_tax_id"], "GB999");
    std::fs::remove_dir_all(backups).ok();
}

/// Products come back from a backup with their options and quantity prices.
#[tokio::test]
async fn products_are_backed_up_and_restored() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, p) = call(
        &app,
        Method::POST,
        "/products",
        Some(
            json!({ "name": "Dragon", "pieces_per_plate": 6, "notes": "Wash it", "options": [
            { "name": "Blue", "sku": "DRG-1", "price": 12.5,
              "quantity_prices": [{ "from": 10, "price": 10 }] },
            { "name": "Red", "price": 13 }
        ] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let path = format!("/products/{}", p["id"].as_str().unwrap());
    let zip = backup_zip(&app, &backups).await;
    let (status, _) = call(&app, Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let files = edit_data(&zip, |text| text);
    let (status, answer) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (_, back) = call(&app, Method::GET, &path, None).await;
    assert_eq!(back["options"], p["options"]);
    assert_eq!(back["notes"], "Wash it");
    assert_eq!(back["pieces_per_plate"], 6);
    std::fs::remove_dir_all(backups).ok();
}

/// A backup from before tax rates: its orders' tax stays as it was typed,
/// collected by the seller, with every item taxable, and tax stays off.
#[tokio::test]
async fn an_older_backup_keeps_its_typed_tax() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let (status, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(
            json!({ "items": [{ "description": "Sign", "quantity": 1, "unit_price": 30 }],
                     "tax": 2.4 }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let id = order["id"].as_str().unwrap().to_string();
    let zip = backup_zip(&app, &backups).await;

    // As an older version made it: none of the tax tables or columns.
    let files: Vec<_> = unzip(&zip)
        .into_iter()
        .filter(|(n, _)| n != "manifest.json")
        .map(|(n, d)| {
            if n != "rollcall.json" {
                return (n, d);
            }
            let mut data: Value = serde_json::from_slice(&d).unwrap();
            let tables = data["tables"].as_object_mut().unwrap();
            for t in ["tax_rates", "tax_rate_parts", "order_tax", "order_taxes"] {
                assert!(tables.remove(t).is_some(), "{t}");
            }
            for (t, cols) in [
                (
                    "orders",
                    &["tax_included", "tax_mode", "tax_collected_by"][..],
                ),
                (
                    "order_items",
                    &["taxable", "discount_share", "tax_amount"][..],
                ),
                (
                    "user_settings",
                    &["tax_enabled", "tax_country", "tax_id_label", "tax_id"][..],
                ),
            ] {
                for row in tables[t].as_array_mut().unwrap() {
                    for c in cols {
                        assert!(row.as_object_mut().unwrap().remove(*c).is_some(), "{t}.{c}");
                    }
                }
            }
            (n, data.to_string().into_bytes())
        })
        .collect();
    let (status, answer) = restore_upload(&app, &files).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(
        (o["tax"].as_f64(), o["total"].as_f64()),
        (Some(2.4), Some(32.4)),
        "{o}"
    );
    let back = tables_of(&backup_zip(&app, &backups).await);
    let row = &back["orders"][0];
    assert_eq!(row["tax_mode"], "manual", "{row}");
    assert_eq!(row["tax_collected_by"], "seller", "{row}");
    assert_eq!(amount(&row["tax_included"]), Some(0.0), "{row}");
    assert_eq!(back["order_items"][0]["taxable"], true);
    assert_eq!(back["user_settings"][0]["tax_enabled"], false);
    std::fs::remove_dir_all(backups).ok();
}
