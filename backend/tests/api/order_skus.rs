//! The SKU of an order's item: kept, changed, cleared, searched and in its
//! history.

use super::*;

async fn put(app: &Router, o: &Value, item: Value) -> (StatusCode, Value) {
    let mut item = item;
    item["id"] = o["items"][0]["id"].clone();
    call(
        app,
        Method::PUT,
        &format!("/orders/{}", o["id"].as_str().unwrap()),
        Some(json!({ "items": [item] })),
    )
    .await
}

#[tokio::test]
async fn an_item_keeps_its_sku() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [
            { "description": "Dragon", "unit_price": 18, "sku": "  DRG-1 " }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(o["items"][0]["sku"], "DRG-1");

    // Left out, as a program that doesn't know of it saves, it stays.
    let (status, o) = put(
        &app,
        &o,
        json!({ "description": "Blue dragon", "unit_price": 18 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["items"][0]["sku"], "DRG-1");

    // The search finds it, whatever its capitals.
    let (_, found) = call(&app, Method::GET, "/orders?q=drg-1", None).await;
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");

    // Changed, its history says so; empty, it has none.
    let (_, o) = put(
        &app,
        &o,
        json!({ "description": "Blue dragon", "unit_price": 18, "sku": "DRG-2" }),
    )
    .await;
    assert_eq!(o["items"][0]["sku"], "DRG-2");
    let (_, h) = call(
        &app,
        Method::GET,
        &format!("/orders/{}/history", o["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert!(
        h.as_array().unwrap().iter().any(|e| {
            e["changes"]["items"][0][0]["sku"] == "DRG-1"
                && e["changes"]["items"][1][0]["sku"] == "DRG-2"
        }),
        "{h}"
    );
    let (_, o) = put(
        &app,
        &o,
        json!({ "description": "Blue dragon", "unit_price": 18, "sku": "" }),
    )
    .await;
    assert_eq!(o["items"][0]["sku"], Value::Null);

    let (status, e) = put(
        &app,
        &o,
        json!({ "description": "Blue dragon", "unit_price": 18, "sku": "x".repeat(101) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
}
