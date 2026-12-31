//! Products: one model with its options, their SKUs, prices and quantity
//! prices, shared in the shop.

use super::*;

async fn model(app: &Router, name: &str) -> String {
    let (status, m) = post_files(
        app,
        "/models",
        &[("name", name)],
        &[("a.stl", b"solid a\nendsolid a\n")],
    )
    .await;
    assert!(status.is_success(), "{m}");
    m["id"].as_str().unwrap().to_string()
}

fn dragon(model: &str) -> Value {
    json!({
        "name": "  Dragon ", "model_id": model, "pieces_per_plate": 6, "notes": "Wash off the brim",
        "options": [
            { "name": "Blue", "sku": " DRG-1 ", "price": 12.5,
              "quantity_prices": [{ "from": 50, "price": 8 }, { "from": 10, "price": 10 }] },
            { "name": "Red", "sku": "DRG-2", "price": 13 }
        ]
    })
}

async fn add(app: &Router, body: Value) -> Value {
    let (status, p) = call(app, Method::POST, "/products", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    p
}

fn path(p: &Value) -> String {
    format!("/products/{}", p["id"].as_str().unwrap())
}

#[tokio::test]
async fn a_product_has_options_and_quantity_prices() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Articulated dragon").await;
    let p = add(&app, dragon(&m)).await;
    assert_eq!(p["name"], "Dragon");
    assert_eq!(p["model_name"], "Articulated dragon");
    assert_eq!(p["plates"], 1);
    assert_eq!(p["pieces_per_plate"], 6);
    assert_eq!(p["currency"], "USD");
    assert_eq!(p["version"], 1);
    let blue = &p["options"][0];
    assert_eq!(blue["name"], "Blue");
    assert_eq!(blue["sku"], "DRG-1");
    assert_eq!(blue["price"].as_f64(), Some(12.5));
    // In order of how many, however they were sent.
    assert_eq!(blue["quantity_prices"][0]["from"], 10);
    assert_eq!(blue["quantity_prices"][1]["from"], 50);
    assert_eq!(blue["quantity_prices"][1]["price"].as_f64(), Some(8.0));

    // Changed: the options trade SKUs, a third comes in first, and each
    // keeps its id.
    let red = &p["options"][1];
    let (status, now) = call(
        &app,
        Method::PUT,
        &path(&p),
        Some(json!({ "name": "Dragon", "version": 1, "options": [
            { "name": "Green", "price": 11 },
            { "id": blue["id"], "name": "Blue", "sku": "DRG-2", "price": 12.5 },
            { "id": red["id"], "name": "Red", "sku": "drg-1", "price": 13 }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{now}");
    assert_eq!(now["version"], 2);
    assert_eq!(now["model_id"], Value::Null);
    assert_eq!(now["currency"], "USD");
    assert_eq!(now["options"][1]["id"], blue["id"]);
    assert_eq!(now["options"][1]["sku"], "DRG-2");
    assert_eq!(now["options"][1]["quantity_prices"], json!([]));
    assert_eq!(now["options"][2]["id"], red["id"]);
    assert_eq!(now["options"][2]["sku"], "drg-1");

    // Made from what it was before that change, it's refused.
    let (status, e) = call(
        &app,
        Method::PUT,
        &path(&p),
        Some(json!({ "name": "Old", "version": 1, "options": [{ "price": 1 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");

    let (_, one) = call(&app, Method::GET, &path(&p), None).await;
    assert_eq!(one, now);
    // One option needs no name, and an option left out goes.
    let (status, one) = call(
        &app,
        Method::PUT,
        &path(&p),
        Some(json!({ "name": "Dragon", "options": [{ "id": blue["id"], "price": 9 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{one}");
    assert_eq!(one["options"].as_array().unwrap().len(), 1);
    assert_eq!(one["options"][0]["name"], Value::Null);
    let (_, all) = call(&app, Method::GET, "/products", None).await;
    assert_eq!(all, json!([one]));
}

#[tokio::test]
async fn a_sku_is_used_once_in_a_shop() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Dragon").await;
    let p = add(&app, dragon(&m)).await;
    let tower = |sku: &str| json!({ "name": "Tower", "options": [{ "sku": sku, "price": 5 }] });
    let (status, e) = call(&app, Method::POST, "/products", Some(tower("drg-1"))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("Dragon"),
        "{e}"
    );
    // An archived product still has its own.
    let (status, a) = call(&app, Method::POST, &format!("{}/archive", path(&p)), None).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    assert!(a["archived_at"].is_string(), "{a}");
    let (status, _) = call(&app, Method::POST, "/products", Some(tower("DRG-1"))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, a) = call(&app, Method::POST, &format!("{}/unarchive", path(&p)), None).await;
    assert_eq!(a["archived_at"], Value::Null);
    // Two that only differ by an accent are two.
    add(&app, tower("CAFE")).await;
    add(&app, tower("CAFÉ")).await;

    // Another shop has its own SKUs, and can't see or use these.
    let (kim, _) = as_user(&pool, "kim").await;
    add(&kim, tower("DRG-1")).await;
    let (status, _) = call(&kim, Method::GET, &path(&p), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&kim, Method::DELETE, &path(&p), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&kim, Method::PUT, &path(&p), Some(tower("X"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&kim, Method::POST, "/products", Some(dragon(&m))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Deleted, its SKUs are free again.
    let (status, _) = call(&app, Method::DELETE, &path(&p), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    add(&app, tower("DRG-1")).await;
}

#[tokio::test]
async fn a_product_that_makes_no_sense_is_refused() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let one = |o: Value| json!({ "name": "Dragon", "options": [o] });
    for bad in [
        json!({ "name": " ", "options": [{ "price": 1 }] }),
        json!({ "name": "Dragon", "options": [] }),
        json!({ "name": "Dragon", "plates": 0, "options": [{ "price": 1 }] }),
        // More than an order's item can be printed on.
        json!({ "name": "Dragon", "plates": 101, "options": [{ "price": 1 }] }),
        json!({ "name": "Dragon", "pieces_per_plate": 0, "options": [{ "price": 1 }] }),
        // Several plates make one piece, or one plate makes several.
        json!({ "name": "Dragon", "plates": 2, "pieces_per_plate": 2, "options": [{ "price": 1 }] }),
        json!({ "name": "Dragon", "currency": "dollars", "options": [{ "price": 1 }] }),
        // Options told apart by name.
        json!({ "name": "Dragon", "options": [{ "name": "Red", "price": 1 }, { "price": 1 }] }),
        json!({ "name": "Dragon",
                "options": [{ "name": "Red", "price": 1 }, { "name": "red", "price": 1 }] }),
        json!({ "name": "Dragon", "options": [{ "name": "Red", "sku": "A", "price": 1 },
                                             { "name": "Blue", "sku": "a", "price": 1 }] }),
        one(json!({ "price": -1 })),
        one(json!({ "price": 1, "sku": "x".repeat(101) })),
        one(json!({ "price": 1, "id": uuid::Uuid::now_v7() })),
        one(json!({ "price": 1, "quantity_prices": [{ "from": 1, "price": 1 }] })),
        one(
            json!({ "price": 1, "quantity_prices": [{ "from": 5, "price": 1 },
                                                    { "from": 5, "price": 2 }] }),
        ),
    ] {
        let (status, e) = call(&app, Method::POST, "/products", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} {e}");
    }
    let (_, all) = call(&app, Method::GET, "/products", None).await;
    assert_eq!(all, json!([]));
}

#[tokio::test]
async fn deleting_a_model_leaves_its_product() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Articulated dragon").await;
    let p = add(&app, dragon(&m)).await;
    let (status, _) = call(&app, Method::DELETE, &format!("/models/{m}"), None).await;
    assert!(status.is_success());
    let (_, p) = call(&app, Method::GET, &path(&p), None).await;
    assert_eq!(p["model_id"], Value::Null);
    assert_eq!(p["options"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn an_order_item_is_sold_from_a_product() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Articulated dragon").await;
    let p = add(&app, dragon(&m)).await;
    assert_eq!(p["order_count"], 0);
    let blue = &p["options"][0]["id"];
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [
            { "description": "Blue dragon", "unit_price": 9, "product_option_id": blue }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let item = &o["items"][0];
    assert_eq!(&item["product_option_id"], blue);
    assert_eq!(item["product_id"], p["id"]);
    // The order's own price stands, whatever the product's is.
    assert_eq!(item["unit_price"].as_f64(), Some(9.0));
    let order = format!("/orders/{}", o["id"].as_str().unwrap());

    // A copy of the order is sold from it too.
    let (status, copy) = call(&app, Method::POST, &format!("{order}/duplicate"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(&copy["items"][0]["product_option_id"], blue);

    // Used, it's archived rather than deleted.
    let (_, used) = call(&app, Method::GET, &path(&p), None).await;
    assert_eq!(used["order_count"], 2);
    let (status, e) = call(&app, Method::DELETE, &path(&p), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");

    let put = async |change: Value| {
        let mut line = json!({ "id": item["id"], "description": "Blue dragon", "unit_price": 9 });
        line.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        call(&app, Method::PUT, &order, Some(json!({ "items": [line] }))).await
    };
    // Left out it stays, and null takes it away.
    let (_, o) = put(json!({})).await;
    assert_eq!(&o["items"][0]["product_option_id"], blue);
    let (_, o) = put(json!({ "product_option_id": null })).await;
    assert_eq!(o["items"][0]["product_option_id"], Value::Null);
    assert_eq!(o["items"][0]["product_id"], Value::Null);
    let (status, _) = put(json!({ "product_option_id": blue })).await;
    assert_eq!(status, StatusCode::OK);

    // An option taken off the product leaves the order as it was.
    let (status, _) = call(
        &app,
        Method::PUT,
        &path(&p),
        Some(json!({ "name": "Wyvern", "options": [{ "price": 99 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, o) = call(&app, Method::GET, &order, None).await;
    assert_eq!(o["items"][0]["description"], "Blue dragon");
    assert_eq!(o["items"][0]["unit_price"].as_f64(), Some(9.0));
    assert_eq!(o["items"][0]["product_option_id"], Value::Null);

    // Another shop's product isn't there to sell.
    let (kim, _) = as_user(&pool, "kim").await;
    let theirs = add(&kim, json!({ "name": "Vase", "options": [{ "price": 1 }] })).await;
    let (status, _) = put(json!({ "product_option_id": theirs["options"][0]["id"] })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_order_with_two_of_a_product_counts_once() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Dragon").await;
    let p = add(&app, dragon(&m)).await;
    let line = |n: usize| {
        json!({ "description": "Dragon", "unit_price": 9,
                "product_option_id": p["options"][n]["id"] })
    };
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [line(0), line(1)] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let (_, all) = call(&app, Method::GET, "/products", None).await;
    assert_eq!(all[0]["order_count"], 1);
}

/// Typed in by hand, an item says no listing to remember its product for.
#[tokio::test]
async fn a_typed_item_has_no_listing_to_remember() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let m = model(&app, "Dragon").await;
    let p = add(&app, dragon(&m)).await;
    let line = json!({ "description": "Dragon", "product_option_id": p["options"][0]["id"] });
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [line] })),
    )
    .await;
    assert_eq!(o["items"][0]["from_listing"], false);
    let mut line = line;
    line["id"] = o["items"][0]["id"].clone();
    line["remember_product"] = json!(true);
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let (status, _) = call(&app, Method::PUT, &path, Some(json!({ "items": [line] }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
