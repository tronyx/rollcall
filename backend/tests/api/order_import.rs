//! Adding many orders at once, from a file the browser read: with their
//! customers and payments, all or none, and never the same one twice.

use super::*;

async fn import(app: &Router, orders: Value, check: bool) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        "/orders/import",
        Some(json!({ "source": "Shopify", "orders": orders, "check": check })),
    )
    .await
}

async fn orders(app: &Router) -> Vec<Value> {
    let (_, list) = call(app, Method::GET, "/orders", None).await;
    let mut list = list.as_array().unwrap().clone();
    list.sort_by_key(|o| o["number"].as_i64());
    list
}

async fn full(app: &Router, o: &Value) -> Value {
    let id = o["id"].as_str().unwrap();
    call(app, Method::GET, &format!("/orders/{id}"), None)
        .await
        .1
}

fn dana(line1: &str) -> Value {
    json!({ "name": "Dana Reed", "email": "dana@example.com",
            "addresses": [{ "label": "Home", "line1": line1, "city": "Austin" }] })
}

#[tokio::test]
async fn a_file_of_orders_is_checked_then_added() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let file = json!([
        // The newer one first, as shops export them.
        { "number": "#1002", "customer": dana("9 Oak St"), "status": "confirmed",
          "ordered_on": "2026-11-20",
          "items": [{ "description": "Vase", "unit_price": 12 }] },
        { "number": "#1001", "customer": dana("1 Elm St"), "status": "completed",
          "ordered_on": "2026-10-02", "paid": true, "discount": 2, "shipping": 5,
          "tax": 1.5, "carrier": "USPS", "tracking": "94001",
          "items": [
            { "description": "Dragon", "quantity": 2, "unit_price": 10, "sku": "DRG" },
            { "description": "Egg", "unit_price": 3 }
          ] },
        { "number": "#1003", "status": "shipped", "ordered_on": "2026-11-21",
          "items": [{ "description": "Lamp", "unit_price": 30 }] }
    ]);

    let (status, said) = import(&app, file.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(
        said,
        json!({ "created": 3, "new_customers": 1, "skipped": [] })
    );
    assert!(orders(&app).await.is_empty());

    let (status, said) = import(&app, file.clone(), false).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(
        said,
        json!({ "created": 3, "new_customers": 1, "skipped": [] })
    );
    let list = orders(&app).await;
    // Numbered from the oldest, whatever the file's order.
    let refs: Vec<_> = list
        .iter()
        .map(|o| o["external_ref"].as_str().unwrap())
        .collect();
    assert_eq!(refs, ["#1001", "#1002", "#1003"]);
    let first = full(&app, &list[0]).await;
    assert_eq!(first["source"], "Shopify");
    assert_eq!(first["status"], "completed");
    assert_eq!(first["ordered_on"], "2026-10-02");
    assert_eq!(first["total"], 27.5);
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    assert_eq!(first["items"][0]["sku"], "DRG");
    assert_eq!(first["tracking"], "94001");
    // Paid on the day it was ordered.
    assert_eq!(first["payments"][0]["amount"], 27.5);
    assert_eq!(first["payments"][0]["paid_on"], "2026-10-02");
    let second = full(&app, &list[1]).await;
    assert!(second["payments"].as_array().unwrap().is_empty());
    // It shipped, but not at the moment it was imported.
    let third = full(&app, &list[2]).await;
    assert_eq!(third["status"], "shipped");
    assert!(third["shipped_at"].is_null());

    // One customer, with both the addresses their orders went to.
    let (_, customers) = call(&app, Method::GET, "/customers", None).await;
    assert_eq!(customers.as_array().unwrap().len(), 1);
    assert_eq!(customers[0]["addresses"].as_array().unwrap().len(), 2);
    assert_eq!(first["customer_details"]["address"]["line1"], "1 Elm St");
    assert_eq!(second["customer_details"]["address"]["line1"], "9 Oak St");

    // The same file again adds none, and makes no customer or address.
    let (_, said) = import(&app, file, false).await;
    assert_eq!(said["created"], 0);
    assert_eq!(said["new_customers"], 0);
    assert_eq!(said["skipped"][0]["row"], 1);
    assert_eq!(said["skipped"][0]["number"], "#1002");
    assert_eq!(said["skipped"][0]["order_id"], list[1]["id"]);
    assert_eq!(orders(&app).await.len(), 3);
}

#[tokio::test]
async fn an_imported_order_finds_its_customer_address_and_product() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, c) = call(&app, Method::POST, "/customers", Some(dana("1 Elm St"))).await;
    let (status, p) = call(
        &app,
        Method::POST,
        "/products",
        Some(json!({ "name": "Dragon", "options": [{ "name": "", "sku": "drg-1", "price": 18 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let (_, said) = import(
        &app,
        json!([{ "number": "7", "customer": dana(" 1 elm st "),
                 "items": [{ "description": "Dragon, blue", "unit_price": 15, "sku": "DRG-1" }] }]),
        false,
    )
    .await;
    assert_eq!(said["new_customers"], 0, "{said}");
    let o = full(&app, &orders(&app).await[0]).await;
    assert_eq!(o["customer_id"], c["id"]);
    assert_eq!(o["address_id"], c["addresses"][0]["id"]);
    // The product is known by its SKU; the price stays what it sold for.
    assert_eq!(
        o["items"][0]["product_option_id"], p["options"][0]["id"],
        "{o}"
    );
    assert_eq!(o["items"][0]["unit_price"], 15.0);
    // Confirmed unless the file says otherwise.
    assert_eq!(o["status"], "confirmed");
}

#[tokio::test]
async fn the_same_number_from_somewhere_else_is_another_order() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let one = |source: &str| {
        json!({ "source": source, "orders": [
        { "number": "12", "items": [{ "description": "Vase", "unit_price": 1 }] },
        { "number": " 12", "items": [{ "description": "Vase", "unit_price": 1 }] },
        { "items": [{ "description": "No number", "unit_price": 1 }] }
    ] })
    };
    let post = async |body: Value| {
        call(&app, Method::POST, "/orders/import", Some(body))
            .await
            .1
    };
    let said = post(one("Shopify")).await;
    assert_eq!(said["created"], 2, "{said}");
    assert_eq!(
        said["skipped"],
        json!([{ "row": 2, "number": "12", "order_id": null }])
    );
    assert_eq!(post(one("Square")).await["created"], 2);
    // The one without a number can't be told apart, and comes in again.
    assert_eq!(post(one("shopify")).await["created"], 1);

    // Etsy's are kept as reading Etsy keeps them, so it finds them.
    post(one("etsy")).await;
    let last = orders(&app).await.pop().unwrap();
    assert_eq!(last["source"], "Etsy");
}

#[tokio::test]
async fn one_wrong_order_adds_none() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let good = json!({ "number": "1", "customer": dana("1 Elm St"),
                       "items": [{ "description": "Vase", "unit_price": 5 }] });
    let bad = [
        json!({ "number": "2", "items": [] }),
        json!({ "number": "2", "items": [{ "description": "Vase", "quantity": 0 }] }),
        json!({ "number": "2", "discount": 9, "items": [{ "description": "Vase", "unit_price": 5 }] }),
        json!({ "number": "2", "currency": "dollars", "items": [{ "description": "Vase" }] }),
        json!({ "number": "2", "customer": { "name": "" }, "items": [{ "description": "Vase" }] }),
    ];
    for b in bad {
        for check in [true, false] {
            let (status, said) = import(&app, json!([good, b]), check).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{b}: {said}");
            assert!(said.to_string().contains("order 2"), "{said}");
        }
    }
    assert!(orders(&app).await.is_empty());
    let (_, customers) = call(&app, Method::GET, "/customers", None).await;
    assert!(customers.as_array().unwrap().is_empty());

    // It says where they're from, or the next import couldn't tell them.
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/import",
        Some(json!({ "source": " ", "orders": [good] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
