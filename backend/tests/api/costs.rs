//! What an order costs besides its prints: payment fees, packaging and
//! postage, and the time it took.

use super::*;

/// A shop with an order of two $20 dragons, one print of $1.20 counted
/// toward it.
async fn shop() -> (Router, String) {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let mut s = new_spool("Black", "#101010", 1000.0);
    s["price"] = json!(20);
    s["currency"] = json!("USD");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(s)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    call(
        &app,
        Method::POST,
        &format!("/spools/{}/weight", spool["id"].as_str().unwrap()),
        Some(json!({ "kind": "print", "delta_g": -60, "print_name": "Dragons" })),
    )
    .await;
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [
            { "description": "Dragon", "quantity": 2, "unit_price": 20 }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let item = o["items"][0]["id"].as_str().unwrap();
    let (status, o) = call(
        &app,
        Method::POST,
        &format!("{path}/items/{item}/prints"),
        Some(json!({ "print_id": prints[0]["id"], "pieces": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["profit"], json!(38.8));
    (app, path)
}

async fn ok(app: &Router, method: Method, path: &str, body: Value) -> Value {
    let (status, v) = call(app, method, path, Some(body)).await;
    assert!(status.is_success(), "{path}: {status} {v}");
    v
}

async fn refused(app: &Router, method: Method, path: &str, body: Value) -> StatusCode {
    call(app, method, path, Some(body)).await.0
}

#[tokio::test]
async fn a_payment_costs_what_its_method_says_until_corrected() {
    let (app, order) = shop().await;
    let card = ok(
        &app,
        Method::POST,
        "/payment-methods",
        json!({ "name": "Card", "fee_pct": 2.9, "fee_flat": 0.3 }),
    )
    .await;
    assert_eq!(card["fee_pct"], json!(2.9));
    assert_eq!(card["fee_flat"], json!(0.3));

    let pay = format!("{order}/payments");
    // 2.9% of $25 is $0.725: cents round half up.
    let o = ok(
        &app,
        Method::POST,
        &pay,
        json!({ "amount": 25, "method": "card" }),
    )
    .await;
    assert_eq!(o["payments"][0]["fee"], json!(1.03));
    // Another way has no fee, and one that's typed wins.
    let o = ok(
        &app,
        Method::POST,
        &pay,
        json!({ "amount": 5, "method": "Cash" }),
    )
    .await;
    assert_eq!(o["payments"][1]["fee"], Value::Null);
    let o = ok(
        &app,
        Method::POST,
        &pay,
        json!({ "amount": 10, "method": "Card", "fee": 0.5 }),
    )
    .await;
    assert_eq!(o["fees"], json!(1.53));
    assert_eq!(o["profit"], json!(37.27));
    // What the customer owes has nothing to do with it.
    assert_eq!(o["balance"], json!(0.0));

    let first = o["payments"][0]["id"].as_str().unwrap().to_string();
    let fee = format!("{pay}/{first}/fee");
    let o = ok(&app, Method::PUT, &fee, json!({ "fee": 1.1 })).await;
    assert_eq!(o["fees"], json!(1.6));
    let (_, history) = call(&app, Method::GET, &format!("{order}/history"), None).await;
    assert_eq!(history[0]["entity"], json!("payment"));
    assert_eq!(history[0]["action"], json!("changed"));
    assert_eq!(history[0]["changes"]["fee"], json!([1.03, 1.1]));

    for bad in [json!({ "fee": -1 }), json!({ "fee": 25.01 })] {
        assert_eq!(
            refused(&app, Method::PUT, &fee, bad).await,
            StatusCode::BAD_REQUEST
        );
    }
    // A refund has none.
    assert_eq!(
        refused(
            &app,
            Method::POST,
            &pay,
            json!({ "kind": "refund", "amount": 5, "fee": 1 })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let o = ok(
        &app,
        Method::POST,
        &pay,
        json!({ "kind": "refund", "amount": 5, "method": "Card" }),
    )
    .await;
    let refund = o["payments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "refund")
        .unwrap()
        .clone();
    assert_eq!(refund["fee"], Value::Null);
    let of_refund = format!("{pay}/{}/fee", refund["id"].as_str().unwrap());
    assert_eq!(
        refused(&app, Method::PUT, &of_refund, json!({ "fee": 1 })).await,
        StatusCode::BAD_REQUEST
    );

    // A voided payment's fee doesn't count, and can't change.
    let void = |id: String| format!("{pay}/{id}/void");
    ok(
        &app,
        Method::POST,
        &void(refund["id"].as_str().unwrap().into()),
        json!({}),
    )
    .await;
    let o = ok(&app, Method::POST, &void(first), json!({})).await;
    assert_eq!(o["fees"], json!(0.5));
    assert_eq!(
        refused(&app, Method::PUT, &fee, json!({ "fee": 1 })).await,
        StatusCode::BAD_REQUEST
    );

    // An app that doesn't know about fees leaves a method's alone.
    let kept = ok(
        &app,
        Method::PUT,
        &format!("/payment-methods/{}", card["id"].as_str().unwrap()),
        json!({ "name": "Credit card" }),
    )
    .await;
    assert_eq!(kept["fee_pct"], json!(2.9));
    assert_eq!(
        refused(
            &app,
            Method::POST,
            "/payment-methods",
            json!({ "name": "X", "fee_pct": 101 })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn an_order_has_costs_and_time_of_its_own() {
    let (app, order) = shop().await;
    let path = format!("{order}/costs");
    // Without a rate, time costs nothing.
    let o = ok(&app, Method::PUT, &path, json!({ "labor_minutes": 30 })).await;
    assert_eq!(o["labor_rate"], Value::Null);
    assert_eq!(o["labor_cost"], json!(0.0));

    let rate = ok(
        &app,
        Method::PUT,
        "/orders/costs",
        json!({ "labor_per_hour": 20 }),
    )
    .await;
    assert_eq!(rate, json!({ "labor_per_hour": 20.0 }));
    let body = json!({
        "costs": [{ "label": " Box ", "amount": 1.25 }, { "label": "Ribbon", "amount": 6 }],
        "labor_minutes": 25
    });
    let o = ok(&app, Method::PUT, &path, body.clone()).await;
    assert_eq!(o["costs"][0], json!({ "label": "Box", "amount": 1.25 }));
    assert_eq!(o["labor_rate"], json!(20.0));
    assert_eq!(o["labor_cost"], json!(8.33));
    assert_eq!(o["profit"], json!(23.22));
    let (_, history) = call(&app, Method::GET, &format!("{order}/history"), None).await;
    assert_eq!(history[0]["changes"]["labor_minutes"], json!([30, 25]));
    let entries = history.as_array().unwrap().len();

    // Your usual rate changing later leaves the order's own.
    ok(
        &app,
        Method::PUT,
        "/orders/costs",
        json!({ "labor_per_hour": 50 }),
    )
    .await;
    let o = ok(&app, Method::PUT, &path, body).await;
    assert_eq!(o["labor_rate"], json!(20.0));
    let (_, history) = call(&app, Method::GET, &format!("{order}/history"), None).await;
    assert_eq!(
        history.as_array().unwrap().len(),
        entries,
        "nothing changed"
    );
    let o = ok(
        &app,
        Method::PUT,
        &path,
        json!({ "labor_minutes": 60, "labor_rate": 15 }),
    )
    .await;
    assert_eq!(o["costs"], json!([]));
    assert_eq!(o["labor_cost"], json!(15.0));

    for bad in [
        json!({ "costs": [{ "label": " ", "amount": 1 }] }),
        json!({ "costs": [{ "label": "Box", "amount": -1 }] }),
        json!({ "costs": vec![json!({ "label": "Box", "amount": 1 }); 21] }),
        json!({ "postage": -1 }),
        json!({ "labor_minutes": -1 }),
        json!({ "labor_minutes": 5, "labor_rate": -1 }),
    ] {
        assert_eq!(
            refused(&app, Method::PUT, &path, bad.clone()).await,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }

    // A copy starts without them, and saving the order keeps them.
    let copy = ok(&app, Method::POST, &format!("{order}/duplicate"), json!({})).await;
    assert_eq!(copy["labor_minutes"], Value::Null);
    let o = ok(
        &app,
        Method::PUT,
        &order,
        json!({ "notes": "Gift", "items": [
            { "id": o["items"][0]["id"], "description": "Dragon", "quantity": 2, "unit_price": 20 }
        ] }),
    )
    .await;
    assert_eq!(o["labor_cost"], json!(15.0));
}

#[tokio::test]
async fn shipping_counts_once_its_postage_is_known() {
    let (app, order) = shop().await;
    let (_, o) = call(&app, Method::GET, &order, None).await;
    let with_shipping = |tax: Value| {
        json!({ "shipping": 6, "tax_details": tax, "items": [
            { "id": o["items"][0]["id"], "description": "Dragon", "quantity": 2, "unit_price": 20 }
        ] })
    };
    // Unknown postage: the shipping charged is taken to have paid for it.
    let saved = ok(&app, Method::PUT, &order, with_shipping(Value::Null)).await;
    assert_eq!(saved["profit"], json!(38.8));

    let path = format!("{order}/costs");
    for (postage, profit) in [(json!(6), 38.8), (json!(4.5), 40.3), (json!(0), 44.8)] {
        let o = ok(&app, Method::PUT, &path, json!({ "postage": postage })).await;
        assert_eq!(o["profit"], json!(profit), "{postage}");
    }
    let o = ok(&app, Method::PUT, &path, json!({})).await;
    assert_eq!(o["postage"], Value::Null);
    assert_eq!(o["profit"], json!(38.8));

    // The VAT inside the shipping isn't yours: $1 of the $6.
    ok(
        &app,
        Method::PUT,
        "/orders/tax",
        json!({ "enabled": true, "country": "GB" }),
    )
    .await;
    let vat = json!({ "mode": "rate", "name": "UK", "label": "VAT", "prices_include": true,
                      "shipping_taxed": true, "parts": [{ "name": "VAT", "rate": 20 }] });
    let before = ok(&app, Method::PUT, &order, with_shipping(vat)).await;
    assert_eq!(before["tax_included"], json!(7.67));
    let after = ok(&app, Method::PUT, &path, json!({ "postage": 4 })).await;
    let gained = after["profit"].as_f64().unwrap() - before["profit"].as_f64().unwrap();
    assert!((gained - 1.0).abs() < 0.001, "{gained}");
}

#[tokio::test]
async fn your_rate_is_for_orders_in_your_currency() {
    let (app, _) = shop().await;
    ok(
        &app,
        Method::PUT,
        "/orders/costs",
        json!({ "labor_per_hour": 20 }),
    )
    .await;
    let o = ok(
        &app,
        Method::POST,
        "/orders",
        json!({ "currency": "EUR", "items": [
            { "description": "Dragon", "quantity": 1, "unit_price": 20 }
        ] }),
    )
    .await;
    let o = ok(
        &app,
        Method::PUT,
        &format!("/orders/{}/costs", o["id"].as_str().unwrap()),
        json!({ "labor_minutes": 60 }),
    )
    .await;
    assert_eq!(o["labor_rate"], Value::Null);
}

#[tokio::test]
async fn a_customers_own_copy_leaves_costs_out() {
    let (app, order) = shop().await;
    let who = ok(&app, Method::POST, "/customers", json!({ "name": "Ada" })).await;
    let who = who["id"].as_str().unwrap();
    let (_, o) = call(&app, Method::GET, &order, None).await;
    ok(
        &app,
        Method::PUT,
        &order,
        json!({ "customer_id": who, "items": [
            { "id": o["items"][0]["id"], "description": "Dragon", "quantity": 2, "unit_price": 20 }
        ] }),
    )
    .await;
    let o = ok(
        &app,
        Method::POST,
        &format!("{order}/payments"),
        json!({ "amount": 40, "method": "Card", "fee": 1.46 }),
    )
    .await;
    let payment = o["payments"][0]["id"].as_str().unwrap();
    ok(
        &app,
        Method::PUT,
        &format!("{order}/payments/{payment}/fee"),
        json!({ "fee": 1.5 }),
    )
    .await;
    ok(
        &app,
        Method::PUT,
        &format!("{order}/costs"),
        json!({ "costs": [{ "label": "Box", "amount": 1 }], "postage": 3,
                "labor_minutes": 10, "labor_rate": 20 }),
    )
    .await;

    let (status, copy) = call(&app, Method::GET, &format!("/customers/{who}/export"), None).await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let o = &copy["orders"][0];
    for field in ["cost", "profit", "postage", "labor_minutes", "labor_rate"] {
        assert_eq!(o[field], Value::Null, "{field}");
    }
    assert_eq!(o["fees"], json!(0.0));
    assert_eq!(o["labor_cost"], json!(0.0));
    assert_eq!(o["costs"], json!([]));
    assert_eq!(o["payments"][0]["amount"], json!(40.0));
    assert_eq!(o["payments"][0]["fee"], Value::Null);
    let history = copy["history"].to_string();
    assert!(history.contains("payment"), "{history}");
    for word in ["fee", "costs", "postage", "labor"] {
        assert!(!history.contains(word), "{word}: {history}");
    }
}

#[tokio::test]
async fn only_the_shop_reaches_its_costs() {
    let pool = test_db().await;
    let (sam, _) = as_user(&pool, "sam").await;
    let (kim, _) = as_user(&pool, "kim").await;
    let o = ok(
        &sam,
        Method::POST,
        "/orders",
        json!({ "items": [{ "description": "Vase", "unit_price": 12 }] }),
    )
    .await;
    let order = format!("/orders/{}", o["id"].as_str().unwrap());
    let o = ok(
        &sam,
        Method::POST,
        &format!("{order}/payments"),
        json!({ "amount": 12 }),
    )
    .await;
    let fee = format!(
        "{order}/payments/{}/fee",
        o["payments"][0]["id"].as_str().unwrap()
    );
    for (path, body) in [
        (format!("{order}/costs"), json!({ "labor_minutes": 5 })),
        (fee, json!({ "fee": 1 })),
    ] {
        assert_eq!(
            refused(&kim, Method::PUT, &path, body).await,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}
