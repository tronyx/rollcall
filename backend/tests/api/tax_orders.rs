//! Tax on orders: an order works its tax out from a saved rate it copies,
//! from a percent typed for it, or has none for a reason; and old clients
//! that type the one Tax amount keep working.

use super::*;

/// An amount in an answer, as a number.
fn amount(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| panic!("not an amount: {v}"))
}

/// Turns tax on and saves Austin, TX (6.25 + 1 + 1, shipping taxed),
/// giving its id.
async fn austin(app: &Router) -> String {
    let (status, t) = call(
        app,
        Method::PUT,
        "/orders/tax",
        Some(json!({ "enabled": true, "country": "US", "tax_id": "TX-1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let (status, r) = call(
        app,
        Method::POST,
        "/orders/tax-rates",
        Some(json!({
            "name": "Austin, TX",
            "label": "Sales tax",
            "country": "US",
            "region": "TX",
            "postal_prefixes": ["787"],
            "shipping_taxed": true,
            "parts": [
                { "name": "Texas", "rate": 6.25 },
                { "name": "City", "rate": 1 },
                { "name": "Transit", "rate": 1 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    r["id"].as_str().unwrap().to_string()
}

/// Two signs at 10.00, 5.00 shipping, 2.00 off.
fn signs(tax_details: Value) -> Value {
    json!({
        "shipping": 5,
        "discount": 2,
        "tax_details": tax_details,
        "items": [{ "description": "Sign", "quantity": 2, "unit_price": 10 }]
    })
}

async fn post_order(app: &Router, body: Value) -> Value {
    let (status, o) = call(app, Method::POST, "/orders", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

async fn put_order(app: &Router, id: &str, body: Value) -> Value {
    let (status, o) = call(app, Method::PUT, &format!("/orders/{id}"), Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{o}");
    o
}

/// The order sent back as an old client would: what it read, less the tax
/// fields it doesn't know.
fn as_read(o: &Value) -> Value {
    json!({
        "shipping": o["shipping"],
        "discount": o["discount"],
        "tax": o["tax"],
        "notes": "Gift wrap",
        "items": o["items"].as_array().unwrap().iter().map(|i| json!({
            "id": i["id"], "description": i["description"], "quantity": i["quantity"],
            "unit_price": i["unit_price"]
        })).collect::<Vec<_>>()
    })
}

#[tokio::test]
async fn old_clients_keep_typing_the_tax() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    austin(&app).await;
    let o = post_order(
        &app,
        json!({ "tax": 1.5, "items": [{ "description": "Sign", "unit_price": 10 }] }),
    )
    .await;
    assert_eq!(amount(&o["tax"]), 1.5);
    assert_eq!(amount(&o["tax_included"]), 0.0);
    assert_eq!(o["tax_mode"], "manual");
    assert_eq!(o["tax_collected_by"], "seller");
    assert_eq!(o["tax_details"], Value::Null);
    assert_eq!(amount(&o["total"]), 11.5);
    assert_eq!(amount(&o["before_tax"]), 10.0);
    assert_eq!(o["items"][0]["taxable"], true);
    assert_eq!(o["items"][0]["tax_amount"], Value::Null);

    // Neither tax nor a rate: no tax, and nothing worked out by surprise.
    let o = post_order(
        &app,
        json!({ "items": [{ "description": "Sign", "unit_price": 10 }] }),
    )
    .await;
    assert_eq!(amount(&o["tax"]), 0.0);
    assert_eq!(o["tax_mode"], "manual");

    // A manual order changed without its tax has none, as before.
    let id = o["id"].as_str().unwrap();
    let mut body = as_read(&o);
    body.as_object_mut().unwrap().remove("tax");
    let o = put_order(&app, id, body).await;
    assert_eq!(amount(&o["tax"]), 0.0);
    assert_eq!(o["tax_mode"], "manual");
}

#[tokio::test]
async fn an_order_works_its_tax_out_from_a_saved_rate() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let o = post_order(&app, signs(json!({ "mode": "rate", "rate_id": rate }))).await;
    // 18.00 of signs and 5.00 of shipping taxed at 8.25%: 1.8975, so 1.90.
    assert_eq!(o["tax_mode"], "rate");
    assert_eq!(amount(&o["tax"]), 1.9);
    assert_eq!(amount(&o["tax_included"]), 0.0);
    assert_eq!(amount(&o["total"]), 24.9);
    assert_eq!(amount(&o["before_tax"]), 23.0);
    assert_eq!(amount(&o["balance"]), 24.9);
    let t = &o["tax_details"];
    assert_eq!(t["rate_id"], json!(rate));
    assert_eq!(t["name"], "Austin, TX");
    assert_eq!(t["label"], "Sales tax");
    assert_eq!(t["source"], "saved");
    assert_eq!(t["shipping_taxed"], true);
    assert_eq!(t["changed_by_hand"], false);
    assert_eq!(t["seller_tax_id"], "TX-1234567");
    assert_eq!(amount(&t["total_rate"]), 8.25);
    // The parts share the tax, the odd cent to the largest remainder.
    let parts: Vec<(String, f64, f64, f64)> = t["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap().to_string(),
                amount(&p["rate"]),
                amount(&p["taxable_amount"]),
                amount(&p["tax_amount"]),
            )
        })
        .collect();
    assert_eq!(
        parts,
        vec![
            ("Texas".into(), 6.25, 23.0, 1.44),
            ("City".into(), 1.0, 23.0, 0.23),
            ("Transit".into(), 1.0, 23.0, 0.23),
        ]
    );
    // And so do the signs and the shipping.
    assert_eq!(amount(&o["items"][0]["tax_amount"]), 1.49);
    assert_eq!(amount(&t["shipping_tax"]), 0.41);

    let (_, got) = call(
        &app,
        Method::GET,
        &format!("/orders/{}", o["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(got["tax_details"], o["tax_details"]);
    assert_eq!(amount(&got["tax"]), 1.9);
}

#[tokio::test]
async fn changing_a_saved_rate_changes_no_order() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let o = post_order(&app, signs(json!({ "mode": "rate", "rate_id": rate }))).await;
    let id = o["id"].as_str().unwrap().to_string();

    // The city's part goes up to 1.25%.
    let (status, r) = call(
        &app,
        Method::PUT,
        &format!("/orders/tax-rates/{rate}"),
        Some(json!({
            "name": "Austin, TX", "label": "Sales tax", "country": "US", "region": "TX",
            "shipping_taxed": true,
            "parts": [
                { "name": "Texas", "rate": 6.25 },
                { "name": "City", "rate": 1.25 },
                { "name": "Transit", "rate": 1 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (_, got) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(amount(&got["tax"]), 1.9);

    // A script that reads the order and saves it with a note keeps its
    // rate: the tax is worked out again from the order's own copy.
    let o = put_order(&app, &id, as_read(&got)).await;
    assert_eq!(o["tax_mode"], "rate");
    assert_eq!(amount(&o["tax"]), 1.9);
    assert_eq!(o["notes"], "Gift wrap");
    // So does one that leaves the tax out.
    let mut body = as_read(&o);
    body.as_object_mut().unwrap().remove("tax");
    let o = put_order(&app, &id, body).await;
    assert_eq!(o["tax_mode"], "rate");
    assert_eq!(amount(&o["tax"]), 1.9);

    // Picking the saved rate again copies it as it is now: 23.00 at 8.5%.
    let mut body = as_read(&o);
    body["tax_details"] = json!({ "mode": "rate", "rate_id": rate });
    let o = put_order(&app, &id, body).await;
    assert_eq!(amount(&o["tax"]), 1.96);
    assert_eq!(amount(&o["tax_details"]["total_rate"]), 8.5);
    assert_eq!(amount(&o["total"]), 24.96);
}

#[tokio::test]
async fn a_typed_tax_takes_over_and_can_be_undone() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let o = post_order(&app, signs(json!({ "mode": "rate", "rate_id": rate }))).await;
    let id = o["id"].as_str().unwrap().to_string();

    // An old client typing another amount makes it the order's own.
    let mut body = as_read(&o);
    body["tax"] = json!(3);
    let o = put_order(&app, &id, body).await;
    assert_eq!(o["tax_mode"], "manual");
    assert_eq!(amount(&o["tax"]), 3.0);
    assert_eq!(amount(&o["total"]), 26.0);
    // The rate it came from stays, for going back to it.
    assert_eq!(o["tax_details"]["name"], "Austin, TX");
    assert_eq!(o["tax_details"]["changed_by_hand"], true);
    assert_eq!(o["items"][0]["tax_amount"], Value::Null);

    // The order's history says so.
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["changes"]["tax"], json!([1.9, 3.0]), "{h}");
    assert_eq!(
        h[0]["changes"]["tax_mode"],
        json!(["rate", "manual"]),
        "{h}"
    );

    // Back to the calculated tax, from the order's copy.
    let mut body = as_read(&o);
    body["tax_details"] = json!({ "mode": "rate" });
    let o = put_order(&app, &id, body).await;
    assert_eq!(o["tax_mode"], "rate");
    assert_eq!(amount(&o["tax"]), 1.9);
    assert_eq!(o["tax_details"]["changed_by_hand"], false);

    // Typed in the new way, it's the same.
    let mut body = as_read(&o);
    body["tax"] = json!(2.5);
    body["tax_details"] = json!({ "mode": "manual" });
    let o = put_order(&app, &id, body).await;
    assert_eq!(o["tax_mode"], "manual");
    assert_eq!(amount(&o["tax"]), 2.5);
}

#[tokio::test]
async fn tax_inside_the_prices_is_kept_apart() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    austin(&app).await;
    let (_, vat) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(json!({ "name": "UK VAT", "label": "VAT", "country": "GB",
                     "prices_include": true, "parts": [{ "name": "VAT", "rate": 20 }] })),
    )
    .await;
    let o = post_order(
        &app,
        json!({
            "shipping": 3,
            "paid": true,
            "tax_details": { "mode": "rate", "rate_id": vat["id"] },
            "items": [{ "description": "Vase", "unit_price": 12 }]
        }),
    )
    .await;
    // 12.00 with 20% inside it is 10.00 and 2.00 of VAT; shipping isn't taxed.
    assert_eq!(amount(&o["tax"]), 0.0);
    assert_eq!(amount(&o["tax_included"]), 2.0);
    assert_eq!(amount(&o["total"]), 15.0);
    assert_eq!(amount(&o["before_tax"]), 13.0);
    assert_eq!(amount(&o["amount_paid"]), 15.0);
    assert_eq!(amount(&o["balance"]), 0.0);
    assert_eq!(o["tax_details"]["prices_include"], true);
    assert_eq!(amount(&o["items"][0]["tax_amount"]), 2.0);
}

#[tokio::test]
async fn an_item_can_be_left_untaxed() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let o = post_order(
        &app,
        json!({
            "tax_details": { "mode": "rate", "rate_id": rate },
            "items": [
                { "description": "Gift card", "unit_price": 10, "taxable": false },
                { "description": "Sign", "unit_price": 10 }
            ]
        }),
    )
    .await;
    // 10.00 at 8.25% is 0.825: half a cent rounds up.
    assert_eq!(amount(&o["tax"]), 0.83);
    assert_eq!(o["items"][0]["taxable"], false);
    assert_eq!(amount(&o["items"][0]["tax_amount"]), 0.0);
    assert_eq!(amount(&o["items"][1]["tax_amount"]), 0.83);

    // Left out, an item keeps whether it's taxed.
    let id = o["id"].as_str().unwrap();
    let o = put_order(&app, id, as_read(&o)).await;
    assert_eq!(o["items"][0]["taxable"], false);
    assert_eq!(amount(&o["tax"]), 0.83);
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["changes"]["notes"], json!([null, "Gift wrap"]), "{h}");
    assert!(h[0]["changes"].get("items").is_none(), "{h}");
}

#[tokio::test]
async fn no_tax_needs_a_reason() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    austin(&app).await;
    for bad in [
        json!({ "mode": "untaxed" }),
        json!({ "mode": "untaxed", "untaxed_reason": "other" }),
        json!({ "mode": "untaxed", "untaxed_reason": "because" }),
    ] {
        let (status, e) = call(&app, Method::POST, "/orders", Some(signs(bad.clone()))).await;
        assert!(status.is_client_error(), "{bad}: {e}");
    }
    let o = post_order(
        &app,
        json!({
            "tax": 4,
            "tax_details": { "mode": "untaxed", "untaxed_reason": "resale",
                             "untaxed_note": " Certificate on file " },
            "items": [{ "description": "Sign", "unit_price": 10 }]
        }),
    )
    .await;
    assert_eq!(o["tax_mode"], "untaxed");
    assert_eq!(amount(&o["tax"]), 0.0);
    assert_eq!(amount(&o["total"]), 10.0);
    assert_eq!(o["tax_details"]["untaxed_reason"], "resale");
    assert_eq!(o["tax_details"]["untaxed_note"], "Certificate on file");

    // An old client saving it again changes nothing.
    let id = o["id"].as_str().unwrap();
    let o = put_order(&app, id, as_read(&o)).await;
    assert_eq!(o["tax_mode"], "untaxed");
    assert_eq!(o["tax_details"]["untaxed_reason"], "resale");
}

#[tokio::test]
async fn a_rate_typed_for_one_order() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    austin(&app).await;
    let o = post_order(
        &app,
        json!({
            "tax_details": { "mode": "rate", "label": "Sales tax",
                             "parts": [{ "name": "Fair", "rate": 7 }] },
            "items": [{ "description": "Sign", "unit_price": 10 }]
        }),
    )
    .await;
    assert_eq!(amount(&o["tax"]), 0.7);
    assert_eq!(o["tax_details"]["source"], "typed");
    assert_eq!(o["tax_details"]["rate_id"], Value::Null);
    assert_eq!(o["tax_details"]["label"], "Sales tax");
}

#[tokio::test]
async fn a_rate_that_cant_be_used_is_refused() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (other, _) = as_user(&pool, "robin").await;
    let theirs = austin(&other).await;

    // Tax is off.
    let (_, r) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(json!({ "name": "Home", "label": "Tax", "parts": [{ "name": "Tax", "rate": 5 }] })),
    )
    .await;
    let mine = r["id"].as_str().unwrap().to_string();
    let (status, e) = call(
        &app,
        Method::POST,
        "/orders",
        Some(signs(json!({ "mode": "rate", "rate_id": mine }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(e.to_string().contains("Turn on tax"), "{e}");

    let rate = austin(&app).await;
    let (_, _) = call(
        &app,
        Method::POST,
        &format!("/orders/tax-rates/{mine}/archive"),
        None,
    )
    .await;
    for bad in [
        // Another shop's.
        json!({ "mode": "rate", "rate_id": theirs }),
        // Archived.
        json!({ "mode": "rate", "rate_id": mine }),
        // Nothing to work it out from.
        json!({ "mode": "rate" }),
        json!({ "mode": "rate", "parts": [{ "name": "Fair", "rate": 150 }] }),
        json!({ "mode": "rate", "parts": [] }),
    ] {
        let (status, e) = call(&app, Method::POST, "/orders", Some(signs(bad.clone()))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }

    // With a rate, a discount is at most the items and shipping.
    let mut body = signs(json!({ "mode": "rate", "rate_id": rate }));
    body["discount"] = json!(25.01);
    let (status, e) = call(&app, Method::POST, "/orders", Some(body.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    // All of it off makes the order free, and its tax nothing.
    body["discount"] = json!(25);
    let o = post_order(&app, body).await;
    assert_eq!(amount(&o["tax"]), 0.0);
    assert_eq!(amount(&o["total"]), 0.0);

    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

/// A customer with an address in Austin, one in Ohio, and their ids.
async fn customer(app: &Router) -> (String, String, String) {
    let (status, c) = call(
        app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Dana",
            "addresses": [
                { "label": "Home", "line1": "1 Congress Ave", "city": "Austin", "region": "tx",
                  "postal_code": "78701", "country": "United States", "country_code": "US" },
                { "label": "Work", "line1": "2 High St", "city": "Columbus", "region": "OH",
                  "postal_code": "43215", "country": "United States", "country_code": "US" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    (
        c["id"].as_str().unwrap().to_string(),
        c["addresses"][0]["id"].as_str().unwrap().to_string(),
        c["addresses"][1]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn the_totals_are_previewed_with_a_suggested_rate() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let (cid, tx_home, oh_work) = customer(&app).await;
    let (_, texas) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(
            json!({ "name": "Texas", "label": "Sales tax", "country": "US", "region": "TX",
                     "parts": [{ "name": "Texas", "rate": 6.25 }] }),
        ),
    )
    .await;

    // Shipped to Austin: its postcode beats the state's rate.
    let mut body = signs(Value::Null);
    body["customer_id"] = json!(cid);
    body["address_id"] = json!(tx_home);
    let (status, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["tax_mode"], "manual");
    assert_eq!(amount(&p["total"]), 23.0);
    assert_eq!(p["suggestion"]["rate"]["id"], json!(rate), "{p}");
    assert_eq!(p["suggestion"]["message"], Value::Null);

    // With the rate, the sums the order would have.
    body["tax_details"] = json!({ "mode": "rate", "rate_id": rate });
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(amount(&p["tax"]), 1.9);
    assert_eq!(amount(&p["total"]), 24.9);
    assert_eq!(amount(&p["before_tax"]), 23.0);
    assert_eq!(amount(&p["tax_details"]["shipping_tax"]), 0.41);
    assert_eq!(amount(&p["items"][0]["tax_amount"]), 1.49);

    // Shipped to Ohio: no rate covers it, and none is used quietly.
    body["address_id"] = json!(oh_work);
    body["tax_details"] = Value::Null;
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(p["suggestion"]["rate"], Value::Null);
    assert_eq!(
        p["suggestion"]["message"],
        "No saved rate covers OH. Add one, or choose why there is no tax."
    );

    // Picked up: the rate for pickup, once there is one.
    body["delivery_method"] = json!("pickup");
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(p["suggestion"]["rate"], Value::Null);
    assert!(
        p["suggestion"]["message"]
            .as_str()
            .unwrap()
            .contains("pickup"),
        "{p}"
    );
    let (_, _) = call(
        &app,
        Method::PUT,
        &format!("/orders/tax-rates/{}", texas["id"].as_str().unwrap()),
        Some(
            json!({ "name": "Texas", "label": "Sales tax", "country": "US", "region": "TX",
                     "is_home": true, "parts": [{ "name": "Texas", "rate": 6.25 }] }),
        ),
    )
    .await;
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(p["suggestion"]["rate"]["id"], texas["id"]);

    // Two rates that fit as well as each other: the seller picks.
    body["delivery_method"] = json!("ship");
    body["address_id"] = json!(tx_home);
    let (_, _) = call(
        &app,
        Method::POST,
        "/orders/tax-rates",
        Some(
            json!({ "name": "Austin, TX (2)", "label": "Sales tax", "country": "US",
                     "region": "TX", "postal_prefixes": ["787"],
                     "parts": [{ "name": "Tax", "rate": 8.25 }] }),
        ),
    )
    .await;
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body)).await;
    assert_eq!(p["suggestion"]["rate"], Value::Null);
    assert_eq!(p["suggestion"]["ties"].as_array().unwrap().len(), 2, "{p}");

    // A preview saves nothing.
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn an_order_s_preview_uses_its_own_copy() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let o = post_order(&app, signs(json!({ "mode": "rate", "rate_id": rate }))).await;
    let id = o["id"].as_str().unwrap();
    let (_, _) = call(
        &app,
        Method::DELETE,
        &format!("/orders/tax-rates/{rate}"),
        None,
    )
    .await;
    let (_, _) = call(
        &app,
        Method::POST,
        &format!("/orders/tax-rates/{rate}/archive"),
        None,
    )
    .await;

    // One more sign: 38.00 + 5.00 at the copied 8.25% is 3.5475, so 3.55.
    let mut body = signs(json!({ "mode": "rate" }));
    body["items"][0]["quantity"] = json!(4);
    let (status, p) = call(
        &app,
        Method::POST,
        &format!("/orders/totals?order_id={id}"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(amount(&p["tax"]), 3.55);
    assert_eq!(p["tax_details"]["name"], "Austin, TX");

    // Another shop can't preview with it.
    let (other, _) = as_user(&pool, "robin").await;
    let (status, _) = call(
        &other,
        Method::POST,
        &format!("/orders/totals?order_id={id}"),
        Some(signs(json!({ "mode": "rate" }))),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Dana with a resale exemption in Texas, and an address in Austin and one
/// in Ohio: their ids.
async fn exempt_customer(app: &Router, until: &str) -> (String, String, String) {
    let (cid, tx_home, oh_work) = customer(app).await;
    exempt_until(app, &cid, until).await;
    (cid, tx_home, oh_work)
}

/// Gives customer `cid` the Texas resale exemption, ending `until`.
async fn exempt_until(app: &Router, cid: &str, until: &str) {
    let (status, c) = call(
        app,
        Method::PUT,
        &format!("/customers/{cid}"),
        Some(json!({
            "name": "Dana",
            "tax": {
                "status": "exempt", "exempt_reason": "resale", "exempt_region": "TX",
                "exempt_certificate": "4471", "exempt_until": until, "tax_id": "12-3456789"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
}

#[tokio::test]
async fn a_customer_keeps_their_tax_details() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (cid, _, _) = customer(&app).await;
    let (_, c) = call(&app, Method::GET, &format!("/customers/{cid}"), None).await;
    assert_eq!(c["tax"]["status"], "taxable", "{c}");
    assert_eq!(c["tax"]["tax_id"], Value::Null);

    exempt_until(&app, &cid, "2099-06-30").await;
    let (_, c) = call(&app, Method::GET, &format!("/customers/{cid}"), None).await;
    assert_eq!(
        c["tax"],
        json!({
            "status": "exempt", "exempt_reason": "resale", "exempt_region": "TX",
            "exempt_certificate": "4471", "exempt_until": "2099-06-30", "tax_id": "12-3456789"
        })
    );

    // Left out, they're kept; taxable again, the exemption goes.
    let (_, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{cid}"),
        Some(json!({ "name": "Dana R." })),
    )
    .await;
    assert_eq!(c["tax"]["status"], "exempt", "{c}");
    let (_, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{cid}"),
        Some(
            json!({ "name": "Dana", "tax": { "status": "taxable", "exempt_reason": "resale",
                                              "tax_id": "12-3456789" } }),
        ),
    )
    .await;
    assert_eq!(
        c["tax"],
        json!({
            "status": "taxable", "exempt_reason": null, "exempt_region": null,
            "exempt_certificate": null, "exempt_until": null, "tax_id": "12-3456789"
        })
    );

    for (tax, says) in [
        (
            json!({ "status": "exempt" }),
            "Say why the customer is tax exempt.",
        ),
        (
            json!({ "status": "reverse_charge" }),
            "A reverse-charge customer needs their VAT number.",
        ),
    ] {
        let (status, e) = call(
            &app,
            Method::PUT,
            &format!("/customers/{cid}"),
            Some(json!({ "name": "Dana", "tax": tax })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
        assert_eq!(e["error"]["message"], says);
    }

    // Erased, their tax ID and exemption go with them. (With an order, so
    // they're kept, as "Erased customer".)
    exempt_until(&app, &cid, "2099-06-30").await;
    let mut body = signs(Value::Null);
    body["customer_id"] = json!(cid);
    post_order(&app, body).await;
    let (_, erased) = call(&app, Method::POST, &format!("/customers/{cid}/erase"), None).await;
    assert_eq!(erased["tax"]["status"], "taxable", "{erased}");
    assert_eq!(erased["tax"]["tax_id"], Value::Null);
    assert_eq!(erased["tax"]["exempt_certificate"], Value::Null);
}

#[tokio::test]
async fn an_exempt_customer_is_suggested_no_tax() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let rate = austin(&app).await;
    let (cid, tx_home, oh_work) = exempt_customer(&app, "2099-06-30").await;

    // In Texas, where the exemption is: no tax, with the certificate.
    let mut body = signs(Value::Null);
    body["customer_id"] = json!(cid);
    body["address_id"] = json!(tx_home);
    let (status, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["suggestion"]["rate"], Value::Null, "{p}");
    assert_eq!(p["suggestion"]["untaxed_reason"], "resale");
    assert_eq!(p["suggestion"]["untaxed_note"], "Certificate 4471");
    assert_eq!(p["suggestion"]["warning"], Value::Null);

    // Shipped to Ohio, the Texas exemption doesn't count.
    body["address_id"] = json!(oh_work);
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(p["suggestion"]["untaxed_reason"], Value::Null, "{p}");
    assert!(p["suggestion"]["message"].as_str().unwrap().contains("OH"));

    // Ended, it's said, and the rate is suggested as for anyone.
    exempt_until(&app, &cid, "2026-01-31").await;
    body["address_id"] = json!(tx_home);
    body["ordered_on"] = json!("2026-03-01");
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body.clone())).await;
    assert_eq!(p["suggestion"]["rate"]["id"], json!(rate), "{p}");
    assert_eq!(p["suggestion"]["untaxed_reason"], Value::Null);
    assert_eq!(
        p["suggestion"]["warning"],
        "Dana's tax exemption ended on Jan 31, 2026."
    );
    // An order from before it ended still counts it.
    body["ordered_on"] = json!("2026-01-15");
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body)).await;
    assert_eq!(p["suggestion"]["untaxed_reason"], "resale", "{p}");
}

#[tokio::test]
async fn a_reverse_charge_customer_is_suggested_no_vat() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    austin(&app).await;
    let (cid, tx_home, _) = customer(&app).await;
    let (status, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{cid}"),
        Some(json!({ "name": "Dana", "tax": { "status": "reverse_charge",
                                              "tax_id": "DE123456789" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    let mut body = signs(Value::Null);
    body["customer_id"] = json!(cid);
    body["address_id"] = json!(tx_home);
    let (_, p) = call(&app, Method::POST, "/orders/totals", Some(body)).await;
    assert_eq!(p["suggestion"]["rate"], Value::Null, "{p}");
    assert_eq!(p["suggestion"]["untaxed_reason"], "reverse_charge");
}

#[tokio::test]
async fn an_order_keeps_the_customer_s_tax_id_as_it_was() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (cid, tx_home, _) = exempt_customer(&app, "2099-06-30").await;
    let mut body = signs(Value::Null);
    body["customer_id"] = json!(cid);
    body["address_id"] = json!(tx_home);
    let o = post_order(&app, body).await;
    let id = o["id"].as_str().unwrap();
    // A quote follows the customer.
    assert_eq!(o["customer_details"]["tax_id"], "12-3456789", "{o}");
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _) = call(
        &app,
        Method::PUT,
        &format!("/customers/{cid}"),
        Some(json!({ "name": "Dana", "tax": { "status": "taxable", "tax_id": "99-0000000" } })),
    )
    .await;
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["customer_details"]["tax_id"], "12-3456789", "{o}");
}
