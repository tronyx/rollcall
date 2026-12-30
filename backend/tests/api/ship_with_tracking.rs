//! Marking an order shipped with its carrier and tracking number in the
//! same call, as shipping several at once does.

use super::*;

async fn ready(app: &Router) -> String {
    let (status, o) = call(
        app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "ready", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn shipping_keeps_the_carrier_and_tracking_given() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = ready(&app).await;
    let (status, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "shipped", "carrier": " USPS ", "tracking": "9400 1000" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["status"], "shipped");
    assert_eq!(o["carrier"], "USPS");
    assert_eq!(o["tracking"], "9400 1000");
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert!(
        h.as_array()
            .unwrap()
            .iter()
            .any(|e| e["changes"]["tracking"] == json!([null, "9400 1000"])),
        "{h}"
    );

    // Left out, they stay; blank, they're cleared.
    let id2 = ready(&app).await;
    call(
        &app,
        Method::POST,
        &format!("/orders/{id2}/status"),
        Some(json!({ "status": "shipped", "carrier": "UPS" })),
    )
    .await;
    let (_, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id2}/status"),
        Some(json!({ "status": "shipped", "tracking": "1Z99" })),
    )
    .await;
    assert_eq!(o["carrier"], "UPS", "{o}");
    assert_eq!(o["tracking"], "1Z99");
    let (_, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id2}/status"),
        Some(json!({ "status": "shipped", "carrier": "" })),
    )
    .await;
    assert_eq!(o["carrier"], Value::Null, "{o}");
}

#[tokio::test]
async fn only_shipping_takes_tracking() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = ready(&app).await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "completed", "tracking": "1Z99" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "shipped", "tracking": "x".repeat(201) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// What the label cost comes with the shipping, and never replaces a
/// postage the order has.
#[tokio::test]
async fn shipping_keeps_what_the_label_cost() {
    let app = app(test_db().await).await;
    let ship = |id: String, body: Value| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                &format!("/orders/{id}/status"),
                Some(body),
            )
            .await
        }
    };
    let id = ready(&app).await;
    let (s, o) = ship(
        id.clone(),
        json!({ "status": "shipped", "carrier": "UPS", "tracking": "1Z1", "postage": 6.26 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{o}");
    assert_eq!(o["postage"], json!(6.26));
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert!(h.to_string().contains("\"postage\":[null,6.26]"), "{h}");

    // Shipped again, or with one typed before: it stays.
    let (_, o) = ship(id, json!({ "status": "shipped", "postage": 9 })).await;
    assert_eq!(o["postage"], json!(6.26));
    let typed = ready(&app).await;
    call(
        &app,
        Method::PUT,
        &format!("/orders/{typed}/costs"),
        Some(json!({ "postage": 0 })),
    )
    .await;
    let (_, o) = ship(typed, json!({ "status": "shipped", "postage": 5 })).await;
    assert_eq!(o["postage"], json!(0.0));

    // Only with shipped, and never below 0.
    for bad in [
        json!({ "status": "ready", "postage": 5 }),
        json!({ "status": "shipped", "postage": -1 }),
    ] {
        let id = ready(&app).await;
        let (s, e) = ship(id.clone(), bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");
        let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
        assert_ne!(o["status"], "shipped");
        assert_eq!(o["postage"], Value::Null);
    }
}
