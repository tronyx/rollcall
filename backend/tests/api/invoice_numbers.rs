//! Invoice numbers: an order gets one the first time it's past Quote, from
//! a count of the shop's own, so invoices have no gaps and none is given
//! twice. Quotes and quotes that are cancelled take none.

use super::*;

async fn quote(app: &Router) -> String {
    let (status, o) = call(
        app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Sign", "quantity": 1, "unit_price": 10 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(o["invoice_number"], Value::Null, "{o}");
    o["id"].as_str().unwrap().to_string()
}

async fn set(app: &Router, id: &str, status: &str) -> Value {
    let (code, o) = call(
        app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": status })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{o}");
    o
}

#[tokio::test]
async fn invoices_are_numbered_with_no_gaps() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let a = quote(&app).await;
    let skipped = quote(&app).await;
    let b = quote(&app).await;

    // Confirmed, in the order they're confirmed; quotes take none.
    assert_eq!(set(&app, &b, "confirmed").await["invoice_number"], 1);
    assert_eq!(set(&app, &a, "confirmed").await["invoice_number"], 2);
    // A quote that's cancelled was never invoiced.
    assert_eq!(
        set(&app, &skipped, "cancelled").await["invoice_number"],
        Value::Null
    );

    // An order made past Quote gets the next one.
    let (_, c) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "ready",
                     "items": [{ "description": "Sign", "quantity": 1, "unit_price": 10 }] })),
    )
    .await;
    assert_eq!(c["invoice_number"], 3, "{c}");

    // Its number stays with it: cancelled, back to Quote and on again.
    assert_eq!(set(&app, &a, "cancelled").await["invoice_number"], 2);
    assert_eq!(set(&app, &b, "quote").await["invoice_number"], 1);
    assert_eq!(set(&app, &b, "confirmed").await["invoice_number"], 1);
    // Changing the order leaves it too.
    let (_, o) = call(
        &app,
        Method::PUT,
        &format!("/orders/{b}"),
        Some(json!({ "notes": "Rush",
                     "items": [{ "description": "Sign", "quantity": 2, "unit_price": 10 }] })),
    )
    .await;
    assert_eq!(o["invoice_number"], 1, "{o}");

    // Each shop counts its own.
    let (other, _) = as_user(&pool, "pat").await;
    let p = quote(&other).await;
    assert_eq!(set(&other, &p, "confirmed").await["invoice_number"], 1);
}
