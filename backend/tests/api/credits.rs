//! Credits: some of an order taken back, with its tax, on a credit note of
//! its own number; the money paid back with it as a refund. The order's
//! total stays what was invoiced, and what it comes to now is less.

use super::*;

/// An amount in an answer, as a number.
fn amount(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| panic!("not an amount: {v}"))
}

/// Tax on, and the tax review's first example: two dragons at 18.00 and an
/// egg at 24.95, 5.00 off, 8.50 shipping, taxed 8.25% in Austin. Confirmed,
/// and paid if `paid`. Gives the order.
async fn dragons(app: &Router, paid: bool) -> Value {
    let (status, _) = call(
        app,
        Method::PUT,
        "/orders/tax",
        Some(json!({ "enabled": true, "country": "US" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, r) = call(
        app,
        Method::POST,
        "/orders/tax-rates",
        Some(json!({
            "name": "Austin, TX", "label": "Sales tax", "country": "US", "region": "TX",
            "shipping_taxed": true,
            "parts": [
                { "name": "Texas", "rate": 6.25 },
                { "name": "City", "rate": 1 },
                { "name": "Transit", "rate": 1 }
            ]
        })),
    )
    .await;
    let (status, o) = call(
        app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed",
            "discount": 5,
            "shipping": 8.5,
            "tax_details": { "mode": "rate", "rate_id": r["id"] },
            "items": [
                { "description": "Dragon", "quantity": 2, "unit_price": 18 },
                { "description": "Dragon egg", "quantity": 1, "unit_price": 24.95 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(amount(&o["tax"]), 5.32, "{o}");
    assert_eq!(amount(&o["total"]), 69.77);
    if paid { pay(app, &o, 69.77).await } else { o }
}

async fn pay(app: &Router, o: &Value, much: f64) -> Value {
    let (status, o) = call(
        app,
        Method::POST,
        &format!("/orders/{}/payments", o["id"].as_str().unwrap()),
        Some(json!({ "amount": much, "method": "Card" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

async fn credit(app: &Router, o: &Value, body: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/orders/{}/credits", o["id"].as_str().unwrap()),
        Some(body),
    )
    .await
}

fn dragon(o: &Value) -> Value {
    o["items"][0]["id"].clone()
}

#[tokio::test]
async fn an_item_comes_back_with_its_tax() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let o = dragons(&app, true).await;

    let (status, o) = credit(
        &app,
        &o,
        json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }],
                "reason": "Broke in the post", "method": "Card" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let c = &o["credits"][0];
    assert_eq!(c["number"], 1, "{c}");
    assert_eq!(amount(&c["charged"]), 16.53);
    assert_eq!(amount(&c["tax"]), 1.37);
    assert_eq!(amount(&c["money"]), 17.9);
    assert_eq!(c["tax_estimated"], false);
    assert_eq!(c["reason"], "Broke in the post");
    assert_eq!(c["items"][0]["quantity"], 1);
    let parts: Vec<f64> = c["taxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| amount(&t["tax_amount"]))
        .collect();
    assert_eq!(parts, [1.04, 0.17, 0.16]);

    // What was invoiced stays; what the order comes to now is less, and
    // the money went back with it.
    assert_eq!(amount(&o["total"]), 69.77);
    assert_eq!(amount(&o["credited"]), 17.9);
    assert_eq!(amount(&o["net_total"]), 51.87);
    assert_eq!(amount(&o["amount_paid"]), 51.87);
    assert_eq!(amount(&o["balance"]), 0.0);
    let refund = o["payments"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(refund["kind"], "refund");
    assert_eq!(amount(&refund["amount"]), 17.9);
    assert_eq!(refund["method"], "Card");
    assert_eq!(c["refund_id"], refund["id"]);

    // The other one lands on what was charged, to the cent.
    let (_, o) = credit(
        &app,
        &o,
        json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }] }),
    )
    .await;
    let c = &o["credits"][1];
    assert_eq!(c["number"], 2);
    assert_eq!(amount(&c["money"]), 17.88);
    let (status, e) = credit(
        &app,
        &o,
        json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Only 0 of the 2")
    );

    // It's in the order's history.
    let (_, h) = call(
        &app,
        Method::GET,
        &format!("/orders/{}/history", o["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert!(h.to_string().contains("credited"), "{h}");
}

#[tokio::test]
async fn shipping_an_amount_or_tax_alone_come_back() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let o = dragons(&app, true).await;

    // Shipping, with the tax on it: 8.50 less its share of nothing off.
    let (status, o) = credit(&app, &o, json!({ "shipping": true })).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let c = &o["credits"][0];
    assert_eq!(amount(&c["shipping"]), 8.5, "{c}");
    assert_eq!(amount(&c["money"]), 8.5 + amount(&c["shipping_tax"]));
    let (status, _) = credit(&app, &o, json!({ "shipping": true })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "shipping twice");

    // Tax alone, as for a certificate that came late.
    let (_, o) = credit(&app, &o, json!({ "tax_only": 1 })).await;
    let c = &o["credits"][1];
    assert_eq!(
        (
            amount(&c["charged"]),
            amount(&c["tax"]),
            amount(&c["money"])
        ),
        (0.0, 1.0, 1.0)
    );

    // An amount for nothing in particular, over what's left, tax and all.
    let (_, o) = credit(&app, &o, json!({ "amount": 10 })).await;
    let c = &o["credits"][2];
    assert_eq!(amount(&c["money"]), 10.0);
    assert!(amount(&c["tax"]) > 0.0, "{c}");
    let left = amount(&o["net_total"]);
    let (status, e) = credit(&app, &o, json!({ "amount": left + 0.01 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    // All of what's left takes all the tax left.
    let (status, o) = credit(&app, &o, json!({ "amount": left })).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(amount(&o["net_total"]), 0.0);
    let tax: f64 = o["credits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| amount(&c["tax"]))
        .sum();
    assert!((tax - 5.32).abs() < 0.001, "{tax}");

    // One kind at a time.
    let (status, _) = credit(&app, &o, json!({ "amount": 1, "tax_only": 1 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = credit(&app, &o, json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_typed_tax_s_share_is_estimated() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed", "discount": 3, "shipping": 5, "tax": 2.49,
            "items": [{ "description": "Dragon", "quantity": 3, "unit_price": 10 }]
        })),
    )
    .await;
    let o = pay(&app, &o, 34.49).await;
    let (_, o) = credit(&app, &o, json!({ "amount": 10 })).await;
    let c = &o["credits"][0];
    assert_eq!(amount(&c["tax"]), 0.72, "{c}");
    assert_eq!(c["tax_estimated"], true);
    // The seller can say how much of it was tax.
    let (_, o) = credit(&app, &o, json!({ "amount": 10, "tax": 0.5 })).await;
    let c = &o["credits"][1];
    assert_eq!(amount(&c["tax"]), 0.5, "{c}");
    assert_eq!(c["tax_estimated"], false);
    // An item of it, its share of the discount and tax.
    let (_, o) = credit(
        &app,
        &o,
        json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }] }),
    )
    .await;
    let c = &o["credits"][2];
    assert_eq!(amount(&c["charged"]), 9.0, "{c}");
    assert_eq!(c["tax_estimated"], true);
}

#[tokio::test]
async fn money_goes_back_only_as_far_as_it_was_paid() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let o = dragons(&app, false).await;
    let body = json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }] });
    let (status, e) = credit(&app, &o, body.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("was paid"),
        "{e}"
    );
    // Not paid back, it lowers what's owed.
    let mut keep = body;
    keep["refund"] = json!(false);
    let (status, o) = credit(&app, &o, keep).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(amount(&o["balance"]), 51.87);
    assert_eq!(o["credits"][0]["refund_id"], Value::Null);

    // A quote has nothing to credit.
    let (_, q) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Sign", "quantity": 1, "unit_price": 10 }] })),
    )
    .await;
    let (status, _) = credit(&app, &q, json!({ "amount": 1, "refund": false })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_credited_order_keeps_its_money() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let o = dragons(&app, true).await;
    let (_, o) = credit(
        &app,
        &o,
        json!({ "items": [{ "item_id": dragon(&o), "quantity": 1 }] }),
    )
    .await;
    let id = o["id"].as_str().unwrap();
    let items = |price: f64| {
        json!([
            { "id": o["items"][0]["id"], "description": "Dragon", "quantity": 2,
              "unit_price": price },
            { "id": o["items"][1]["id"], "description": "Dragon egg", "quantity": 1,
              "unit_price": 24.95 }
        ])
    };
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "discount": 5, "shipping": 8.5, "items": items(17.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("credit note"),
        "{e}"
    );
    // Its other details still change.
    let (status, o) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(
            json!({ "discount": 5, "shipping": 8.5, "notes": "Sent a new one",
                     "items": items(18.0) }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["notes"], "Sent a new one");
    assert_eq!(amount(&o["credited"]), 17.9);
}

#[tokio::test]
async fn a_customer_owes_what_the_order_comes_to_now() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Avery Brooks" })),
    )
    .await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed",
            "customer_id": c["id"],
            "items": [{ "description": "Dragon", "quantity": 4, "unit_price": 25 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let o = pay(&app, &o, 100.0).await;
    let (status, _) = credit(
        &app,
        &o,
        json!({ "amount": 30, "reason": "Late", "method": "Card" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 30 came back and was refunded: they spent 70, paid 70, owe nothing.
    let (_, c) = call(
        &app,
        Method::GET,
        &format!("/customers/{}", c["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(amount(&c["spent"]["USD"]), 70.0, "{c}");
    assert_eq!(amount(&c["paid"]["USD"]), 70.0, "{c}");
    assert!(c["owed"].get("USD").is_none(), "{c}");
}
