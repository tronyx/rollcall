//! Queue entries for order items: one run of a model for several orders,
//! with how many pieces each copy makes.

use super::*;

/// Signed in, with a one-plate model. Gives the app, the pool and the
/// model's id.
async fn with_model() -> (Router, Db, String) {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let gcode = orca_gcode(&[("Bambu PLA Basic", "4")]);
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
    ]);
    let (_, m) = post_files(&app, "/models", &[], &[("Clip.gcode.3mf", &threemf)]).await;
    (app, pool, m["id"].as_str().unwrap().to_string())
}

async fn order(app: &Router, model: Option<&str>, pieces: i32, due: &str) -> Value {
    let (status, o) = call(
        app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed",
            "due_date": due,
            "items": [{ "description": "Clip", "quantity": pieces, "unit_price": 1,
                        "model_id": model }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

fn item(o: &Value) -> Value {
    o["items"][0]["id"].clone()
}

#[tokio::test]
async fn one_entry_prints_for_several_orders() {
    let (app, _, model) = with_model().await;
    let late = order(&app, Some(&model), 20, "2026-12-20").await;
    let soon = order(&app, Some(&model), 8, "2026-12-10").await;

    let (status, e) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model, "pieces_each": 14, "for_items": [
            { "order_item_id": item(&late), "pieces": 20 },
            { "order_item_id": item(&soon), "pieces": 8 }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    // 28 pieces at 14 a plate: two copies.
    assert_eq!(e["copies"], 2);
    assert_eq!(e["pieces_each"], 14);
    // The order due first comes first.
    let f = e["for_items"].as_array().unwrap();
    assert_eq!(f.len(), 2, "{e}");
    assert_eq!(f[0]["order_id"], soon["id"]);
    assert_eq!(f[0]["number"], soon["number"]);
    assert_eq!(f[0]["pieces"], 8);
    assert_eq!(f[0]["due_date"], "2026-12-10");
    assert_eq!(f[1]["pieces"], 20);

    // Changing it to one order keeps its pieces each.
    let id = e["id"].as_str().unwrap();
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/queue/{id}"),
        Some(json!({ "copies": 1, "for_items": [{ "order_item_id": item(&soon), "pieces": 8 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["pieces_each"], 14);
    assert_eq!(e["for_items"].as_array().unwrap().len(), 1);
    // Left out, they stay.
    let (_, e) = call(
        &app,
        Method::PUT,
        &format!("/queue/{id}"),
        Some(json!({ "copies": 1 })),
    )
    .await;
    assert_eq!(e["for_items"].as_array().unwrap().len(), 1, "{e}");

    // Taking the item off its order takes it off the entry.
    let o = soon["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/orders/{o}"),
        Some(json!({ "status": "confirmed", "items": [{ "description": "Other" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(&app, Method::GET, "/queue", None).await;
    assert_eq!(list[0]["for_items"].as_array().unwrap().len(), 0, "{list}");
}

#[tokio::test]
async fn pieces_each_come_from_the_models_last_print() {
    let (app, pool, model) = with_model().await;
    let o = order(&app, Some(&model), 30, "2026-12-10").await;
    // No print with its pieces set: one a copy.
    let (_, e) = call(
        &app,
        Method::POST,
        "/queue",
        Some(
            json!({ "model_id": model, "for_items": [{ "order_item_id": item(&o), "pieces": 3 }] }),
        ),
    )
    .await;
    assert_eq!(e["pieces_each"], 1);
    assert_eq!(e["copies"], 3);

    // A print of the model made 14.
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 900.0)),
    )
    .await;
    let (_, p) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Clips", "filaments": [{ "spool_id": spool["id"], "grams": 4 }] })),
    )
    .await;
    pool.run(
        rollcall::db::q("UPDATE prints SET model_id = $1, pieces = 14 WHERE id = $2")
            .bind(uuid::Uuid::parse_str(&model).unwrap())
            .bind(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap()),
    )
    .await
    .unwrap();
    let (_, e) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model, "for_items": [{ "order_item_id": item(&o), "pieces": 30 }] })),
    )
    .await;
    assert_eq!(e["pieces_each"], 14);
    assert_eq!(e["copies"], 3);
}

#[tokio::test]
async fn only_the_entrys_own_model_and_real_items() {
    let (app, _, model) = with_model().await;
    let other = order(&app, None, 2, "2026-12-10").await;
    let mine = order(&app, Some(&model), 2, "2026-12-10").await;
    let post = |body: Value| {
        let app = app.clone();
        async move { call(&app, Method::POST, "/queue", Some(body)).await }
    };
    let (status, _) = post(json!({ "model_id": model,
        "for_items": [{ "order_item_id": item(&other), "pieces": 2 }] }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post(json!({ "model_id": model,
        "for_items": [{ "order_item_id": "01a2c1d5-93fa-71a1-98f6-d36ce557dfab", "pieces": 2 }] }))
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for bad in [
        json!([{ "order_item_id": item(&mine), "pieces": 0 }]),
        json!([{ "order_item_id": item(&mine), "pieces": 1 },
               { "order_item_id": item(&mine), "pieces": 1 }]),
    ] {
        let (status, _) = post(json!({ "model_id": model, "for_items": bad })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (status, _) = post(json!({ "model_id": model, "pieces_each": 0 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Queued for an item sold from a product, a copy makes what the product
/// says one plate makes, unless told otherwise.
#[tokio::test]
async fn a_product_says_how_many_a_plate_makes() {
    let (app, _, model) = with_model().await;
    let (status, p) = call(
        &app,
        Method::POST,
        "/products",
        Some(
            json!({ "name": "Clip", "model_id": model, "pieces_per_plate": 6,
                     "options": [{ "price": 1 }] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [
            { "description": "Clip", "quantity": 20, "unit_price": 1, "model_id": model,
              "product_option_id": p["options"][0]["id"] }
        ] })),
    )
    .await;
    let for_items = json!([{ "order_item_id": item(&o), "pieces": 20 }]);
    let (status, e) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model, "for_items": for_items })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    assert_eq!(e["pieces_each"], 6);
    assert_eq!(e["copies"], 4);
    let (_, e) = call(
        &app,
        Method::POST,
        "/queue",
        Some(json!({ "model_id": model, "pieces_each": 10, "for_items": for_items })),
    )
    .await;
    assert_eq!(e["copies"], 2);
}
