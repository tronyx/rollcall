//! Duplicating an order: a new Quote with the same customer, addresses,
//! items and tax choice, and none of the money, prints, dates or numbers.

use super::*;

fn amount(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| panic!("not an amount: {v}"))
}

async fn duplicate(app: &Router, o: &Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/orders/{}/duplicate", o["id"].as_str().unwrap()),
        None,
    )
    .await
}

#[tokio::test]
async fn a_duplicate_is_a_quote_with_the_same_items_and_tax() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    call(
        &app,
        Method::PUT,
        "/orders/tax",
        Some(json!({ "enabled": true, "country": "US" })),
    )
    .await;
    let (_, rate) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(
            json!({ "name": "Austin, TX", "label": "Sales tax", "country": "US",
                     "region": "TX", "parts": [{ "name": "Texas", "rate": 8.25 }] }),
        ),
    )
    .await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Avery Brooks", "addresses": [
            { "label": "Home", "line1": "1402 Elm Ridge Dr", "city": "Austin",
              "region": "TX", "country_code": "US" }
        ] })),
    )
    .await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed",
            "customer_id": c["id"],
            "address_id": c["addresses"][0]["id"],
            "source": "Etsy",
            "external_ref": "4471",
            "discount": 2,
            "shipping": 5,
            "delivery_method": "ship",
            "carrier": "USPS",
            "tracking": "9400",
            "due_date": "2026-12-01",
            "notes": "Gift wrap",
            "paid": true,
            "tax_details": { "mode": "rate", "rate_id": rate["id"] },
            "items": [
                { "description": "Dragon", "quantity": 2, "unit_price": 18, "plates": 2,
                  "notes": "Blue", "sku": "DRG-1" },
                { "description": "Stand", "quantity": 1, "unit_price": 6, "taxable": false }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");

    let (status, d) = duplicate(&app, &o).await;
    assert_eq!(status, StatusCode::CREATED, "{d}");
    assert_ne!(d["id"], o["id"]);
    assert_eq!(d["number"], o["number"].as_i64().unwrap() + 1);
    assert_eq!(d["status"], "quote");
    assert_eq!(d["customer_id"], c["id"]);
    assert_eq!(d["address_id"], o["address_id"]);
    assert_eq!(d["source"], "Etsy");
    assert_eq!(d["delivery_method"], "ship");
    assert_eq!(d["notes"], "Gift wrap");
    assert_eq!(amount(&d["discount"]), 2.0);
    assert_eq!(amount(&d["shipping"]), 5.0);
    // The same items, with their plates, notes and taxed boxes.
    let items = d["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["description"], "Dragon");
    assert_eq!(items[0]["quantity"], 2);
    assert_eq!(items[0]["plates"], 2);
    assert_eq!(items[0]["notes"], "Blue");
    assert_eq!(items[0]["sku"], "DRG-1");
    assert_eq!(items[1]["taxable"], false);
    assert_ne!(items[0]["id"], o["items"][0]["id"]);
    // The same tax, worked out again.
    assert_eq!(d["tax_mode"], "rate");
    assert_eq!(d["tax_details"]["name"], "Austin, TX");
    assert_eq!(amount(&d["tax"]), amount(&o["tax"]));
    assert_eq!(amount(&d["total"]), amount(&o["total"]));
    // None of the money, numbers, dates or shipment.
    assert_eq!(d["payments"].as_array().unwrap().len(), 0);
    assert_eq!(amount(&d["amount_paid"]), 0.0);
    assert!(d["invoice_number"].is_null(), "{d}");
    assert!(d["external_ref"].is_null());
    assert!(d["due_date"].is_null());
    assert!(d["tracking"].is_null());
    assert!(d["paid_at"].is_null());

    // Its history says where it came from.
    let (_, h) = call(
        &app,
        Method::GET,
        &format!("/orders/{}/history", d["id"].as_str().unwrap()),
        None,
    )
    .await;
    let h = h.as_array().unwrap();
    assert!(
        h.iter()
            .any(|e| e["action"] == "duplicated" && e["changes"]["from"][1] == o["number"]),
        "{h:?}"
    );
}

#[tokio::test]
async fn an_archived_rate_or_address_is_left_behind_in_its_own_way() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    call(
        &app,
        Method::PUT,
        "/orders/tax",
        Some(json!({ "enabled": true, "country": "US" })),
    )
    .await;
    let (_, rate) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(json!({ "name": "Old rate", "label": "Sales tax",
                     "parts": [{ "name": "State", "rate": 6 }] })),
    )
    .await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Kim", "addresses": [{ "label": "Home", "line1": "1 Main St" }] })),
    )
    .await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "status": "confirmed",
            "customer_id": c["id"],
            "address_id": c["addresses"][0]["id"],
            "tax_details": { "mode": "rate", "rate_id": rate["id"] },
            "items": [{ "description": "Dragon", "quantity": 1, "unit_price": 100 }]
        })),
    )
    .await;
    // The saved rate is archived and the address deleted (archived, as an
    // order ships there).
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/tax-rates/{}/archive", rate["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    call(
        &app,
        Method::DELETE,
        &format!(
            "/customers/{}/addresses/{}",
            c["id"].as_str().unwrap(),
            c["addresses"][0]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;

    let (status, d) = duplicate(&app, &o).await;
    assert_eq!(status, StatusCode::CREATED, "{d}");
    // The rate comes as the order had it, typed, since the saved one is gone.
    assert_eq!(d["tax_mode"], "rate");
    assert_eq!(d["tax_details"]["source"], "typed");
    assert_eq!(amount(&d["tax"]), 6.0);
    // An address the customer no longer has isn't offered again.
    assert!(d["address_id"].is_null(), "{d}");
    assert_eq!(d["customer_id"], c["id"]);
}

#[tokio::test]
async fn an_unknown_order_is_not_found() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/01a2c1d5-93fa-71a1-98f6-d36ce557dfab/duplicate",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
