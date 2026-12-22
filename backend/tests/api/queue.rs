//! The print queue.

use super::*;

#[tokio::test]
async fn print_queue() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st.clone()).await;

    // A two-plate 3MF: each plate takes 10.5 g of red PETG and 3 g of blue.
    let gcode = orca_gcode(&[("Bambu PETG Basic", "10.5"), ("Bambu PETG Basic", "3")]);
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
        ("Metadata/plate_2.gcode", gcode.as_bytes()),
    ]);
    let (_, m) = post_files(&app, "/models", &[], &[("Benchy.gcode.3mf", &threemf)]).await;
    let model_id = m["id"].as_str().unwrap().to_string();
    // 25 g of red PETG on the shelf.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 25.0)),
    )
    .await;

    let (status, first) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model_id, "plate": 1, "copies": 3, "note": " For the fair " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["model_name"], "Benchy");
    assert_eq!(first["note"], "For the fair");
    assert_eq!(first["done"], 0);
    // Three copies of plate 1: 31.5 g red (6.5 short) and 9 g blue (none).
    assert_eq!(first["covered"], false, "{first}");
    let needs = first["needs"].as_array().unwrap();
    assert_eq!(needs.len(), 2, "{first}");
    assert_eq!(needs[0]["grams"], 31.5);
    assert_eq!(needs[0]["in_stock_g"], 25.0);
    assert_eq!(needs[0]["short_g"], 6.5);
    assert_eq!(needs[1]["short_g"], 9.0);
    let first_id = first["id"].as_str().unwrap().to_string();

    // Adding it kept what the 3MF takes. Showing the queue reads it from
    // the file when it isn't kept, and keeps it after answering.
    let kept = || {
        let pool = pool.clone();
        async move {
            pool.scalar::<Option<String>>(rollcall::db::q(
                "SELECT max(print_info) FROM model_files WHERE format = '3mf'",
            ))
            .await
            .unwrap()
        }
    };
    assert!(kept().await.is_some());
    pool.run(rollcall::db::q("UPDATE model_files SET print_info = NULL"))
        .await
        .unwrap();
    let (status, q) = call(&app, Method::GET, "/queue", None).await;
    assert_eq!(status, StatusCode::OK, "{q}");
    assert_eq!(q[0]["needs"][0]["grams"], 31.5, "{q}");
    let mut waited = 0;
    while kept().await.is_none() {
        assert!(waited < 100, "never kept");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        waited += 1;
    }

    // All plates, once: the red left after the first entry is none.
    let (_, second) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model_id })),
    )
    .await;
    assert_eq!(second["copies"], 1);
    assert_eq!(second["position"], 1);
    assert_eq!(second["needs"][0]["grams"], 21.0);
    assert_eq!(second["needs"][0]["in_stock_g"], 0.0);
    let second_id = second["id"].as_str().unwrap().to_string();

    // A print of the model ticks off the top entry.
    let (status, p) = post_gcode(&app, "Benchy_plate_1.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["model_id"], model_id.as_str());
    let (_, q) = call(&app, Method::GET, "/queue", None).await;
    assert_eq!(
        (&q[0]["done"], &q[1]["done"]),
        (&json!(1), &json!(0)),
        "{q}"
    );
    // Two copies still to print: 21 g of red.
    assert_eq!(q[0]["needs"][0]["grams"], 21.0);

    // Two more printed elsewhere, counted by hand: the entry is done.
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/queue/{first_id}"),
        Some(json!({ "plate": 1, "copies": 3, "done_by_hand": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["done"], 3);
    assert_eq!(e["needs"], json!([]));
    assert_eq!(e["covered"], Value::Null);
    assert_eq!(e["note"], Value::Null);

    // Moved to the top, the second entry gets the print.
    let (status, q) = call(
        &app,
        Method::PUT,
        "/queue/order",
        Some(json!({ "ids": [second_id, first_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{q}");
    assert_eq!(q[0]["id"], second_id.as_str());
    assert_eq!(
        (&q[0]["done"], &q[1]["done"]),
        (&json!(1), &json!(2)),
        "{q}"
    );

    // What isn't allowed.
    for bad in [
        json!({ "copies": 0 }),
        json!({ "copies": 2, "done_by_hand": 3 }),
        json!({ "copies": 2, "plate": 0 }),
    ] {
        let (status, _) = call(&app, Method::PUT, &format!("/queue/{first_id}"), Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &app,
        Method::PUT,
        "/queue/order",
        Some(json!({ "ids": [second_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Someone else's model, entry or printer: not found.
    let (other, _) = as_user_in(st, "other").await;
    let (status, _) = call(
        &other,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model_id })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&other, Method::DELETE, &format!("/queue/{first_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, theirs) = call(&other, Method::GET, "/queue", None).await;
    assert_eq!(theirs, json!([]));
    let (_, printer) = call(
        &other,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Theirs" })),
    )
    .await;
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/queue/{first_id}"),
        Some(json!({ "copies": 3, "printer_id": printer["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Taking one off, then deleting the model, empties the queue.
    let (status, _) = call(&app, Method::DELETE, &format!("/queue/{first_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    call(&app, Method::DELETE, &format!("/models/{model_id}"), None).await;
    let (_, q) = call(&app, Method::GET, "/queue", None).await;
    assert_eq!(q, json!([]));

    std::fs::remove_dir_all(uploads).ok();
}
