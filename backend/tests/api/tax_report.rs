//! The tax report: a period's sales and tax, one table per currency, sales
//! by the day they were ordered and credit notes by their own day.

use super::*;

fn amount(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| panic!("not an amount: {v}"))
}

async fn post(app: &Router, body: Value) -> Value {
    let (status, o) = call(app, Method::POST, "/orders", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

async fn report(app: &Router, from: &str, to: &str) -> Value {
    let (status, r) = call(
        app,
        Method::GET,
        &format!("/orders/tax-report?from={from}&to={to}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    r
}

fn currency<'a>(r: &'a Value, c: &str) -> &'a Value {
    r["currencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["currency"] == c)
        .unwrap_or_else(|| panic!("no {c} in {r}"))
}

/// A November: an Austin sale on the rate, an Etsy sale whose tax Etsy
/// collected, a resale with no tax, a typed tax, a sale in euros, and a
/// quote, a cancelled order with money on it and a December sale left out.
async fn november(app: &Router, pool: &Db) -> Value {
    call(
        app,
        Method::PUT,
        "/orders/tax",
        Some(json!({ "enabled": true, "country": "US" })),
    )
    .await;
    let (_, rate) = call(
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
    let austin = post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-10",
            "discount": 5, "shipping": 8.5,
            "tax_details": { "mode": "rate", "rate_id": rate["id"] },
            "items": [
                { "description": "Dragon", "quantity": 2, "unit_price": 18 },
                { "description": "Dragon egg", "quantity": 1, "unit_price": 24.95 }
            ]
        }),
    )
    .await;
    let etsy = post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-12", "source": "Etsy",
            "discount": 3, "shipping": 5, "tax": 2.49,
            "items": [{ "description": "Dragon", "quantity": 3, "unit_price": 10 }]
        }),
    )
    .await;
    pool.run(
        rollcall::db::q("UPDATE orders SET tax_collected_by = 'marketplace' WHERE number = $1")
            .bind(etsy["number"].as_i64().unwrap() as i32),
    )
    .await
    .unwrap();
    post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-15",
            "tax_details": { "mode": "untaxed", "untaxed_reason": "resale",
                             "untaxed_note": "Certificate 4471" },
            "items": [{ "description": "Sign", "quantity": 10, "unit_price": 10 }]
        }),
    )
    .await;
    post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-20", "tax": 1,
            "items": [{ "description": "Clip", "quantity": 2, "unit_price": 10 }]
        }),
    )
    .await;
    post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-21", "currency": "EUR",
            "items": [{ "description": "Vase", "quantity": 1, "unit_price": 10 }]
        }),
    )
    .await;
    post(
        app,
        json!({
            "ordered_on": "2026-11-22",
            "items": [{ "description": "Quote", "quantity": 1, "unit_price": 500 }]
        }),
    )
    .await;
    let gone = post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-23",
            "items": [{ "description": "Lamp", "quantity": 1, "unit_price": 40 }]
        }),
    )
    .await;
    let id = gone["id"].as_str().unwrap();
    call(
        app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 10 })),
    )
    .await;
    let (status, _) = call(
        app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    post(
        app,
        json!({
            "status": "confirmed", "ordered_on": "2026-12-01",
            "items": [{ "description": "Later", "quantity": 1, "unit_price": 99 }]
        }),
    )
    .await;
    austin
}

#[tokio::test]
async fn a_month_adds_up_by_who_collected_and_why() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    november(&app, &pool).await;
    let r = report(&app, "2026-11-01", "2026-11-30").await;
    assert_eq!(r["from"], "2026-11-01");
    let usd = currency(&r, "USD");
    let s = &usd["summary"];
    // Before tax, after discount: 64.45 + 32 + 100 + 20.
    assert_eq!(amount(&s["sales"]), 216.45, "{s}");
    assert_eq!(amount(&s["shipping"]), 13.5);
    assert_eq!(amount(&s["marketplace_sales"]), 32.0);
    assert_eq!(amount(&s["untaxed_sales"]), 100.0);
    assert_eq!(amount(&s["taxed_sales"]), 84.45);
    assert_eq!(amount(&s["tax_collected"]), 6.32);
    assert_eq!(amount(&s["tax_refunded"]), 0.0);
    assert_eq!(amount(&s["tax_to_pay"]), 6.32);
    assert_eq!(s["orders"], 4);

    let places = usd["places"].as_array().unwrap();
    // Sold with no address, so the place isn't known: a check says so.
    let tx = places
        .iter()
        .find(|p| p["name"] == "Sales tax")
        .expect("Texas");
    assert_eq!(tx["region"], Value::Null);
    assert_eq!(amount(&tx["rate"]), 8.25);
    assert_eq!(amount(&tx["taxed"]), 64.45);
    assert_eq!(amount(&tx["tax"]), 5.32);
    let typed = places
        .iter()
        .find(|p| p["name"] == "Typed tax")
        .expect("typed");
    assert_eq!(typed["rate"], Value::Null);
    assert_eq!(amount(&typed["tax"]), 1.0);

    let untaxed = usd["untaxed"].as_array().unwrap();
    assert_eq!(untaxed.len(), 1, "{untaxed:?}");
    assert_eq!(untaxed[0]["reason"], "resale");
    assert_eq!(amount(&untaxed[0]["sales"]), 100.0);
    assert_eq!(untaxed[0]["notes"], json!(["Certificate 4471"]));

    let m = &usd["marketplaces"][0];
    assert_eq!(m["source"], "Etsy");
    assert_eq!((amount(&m["sales"]), amount(&m["tax"])), (32.0, 2.49));

    let why: Vec<&str> = usd["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["why"].as_str().unwrap())
        .collect();
    assert!(why.contains(&"typed_tax"), "{why:?}");
    assert!(why.contains(&"cancelled_with_money"), "{why:?}");
    assert!(why.contains(&"no_address"), "{why:?}");

    // Each currency on its own; the euro sale had no tax and no reason.
    let eur = currency(&r, "EUR");
    assert_eq!(amount(&eur["summary"]["sales"]), 10.0);
    assert_eq!(eur["untaxed"][0]["reason"], "not_said");
    // One line per order, for the CSV.
    assert_eq!(usd["lines"].as_array().unwrap().len(), 4);
    let line = &usd["lines"][0];
    assert_eq!(line["kind"], "sale");
    assert_eq!(line["date"], "2026-11-10");
}

#[tokio::test]
async fn a_credit_counts_on_its_own_day() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let austin = november(&app, &pool).await;
    let id = austin["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 69.77 })),
    )
    .await;
    let (status, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/credits"),
        Some(json!({ "credited_on": "2026-12-05",
                     "items": [{ "item_id": austin["items"][0]["id"], "quantity": 1 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");

    // November is as it was.
    let nov = report(&app, "2026-11-01", "2026-11-30").await;
    assert_eq!(
        amount(&currency(&nov, "USD")["summary"]["tax_refunded"]),
        0.0
    );
    // December has the credit.
    let dec = report(&app, "2026-12-01", "2026-12-31").await;
    let usd = currency(&dec, "USD");
    let s = &usd["summary"];
    assert_eq!(amount(&s["tax_refunded"]), 1.37, "{s}");
    assert_eq!(amount(&s["credited_sales"]), 16.53);
    assert_eq!(amount(&s["tax_to_pay"]), -1.37);
    let tx = usd["places"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Sales tax")
        .expect("Texas");
    assert_eq!(amount(&tx["refunded"]), 1.37);
    let credit = usd["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["kind"] == "credit")
        .expect("a credit line");
    assert_eq!(credit["credit_number"], "CN-1");
    assert_eq!(credit["date"], "2026-12-05");
    assert_eq!(amount(&credit["tax"]), -1.37);
}

#[tokio::test]
async fn a_period_needs_its_dates_in_order() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, _) = call(
        &app,
        Method::GET,
        "/orders/tax-report?from=2026-12-01&to=2026-11-01",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, r) = call(
        &app,
        Method::GET,
        "/orders/tax-report?from=2026-01-01&to=2026-01-31",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(r["currencies"], json!([]));
}

#[tokio::test]
async fn taxed_sales_go_by_where_they_went() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    november(&app, &pool).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Dana",
            "addresses": [{ "label": "Home", "line1": "1 Congress Ave", "city": "Austin",
                            "region": "TX", "postal_code": "78701",
                            "country": "United States", "country_code": "US" }]
        })),
    )
    .await;
    let (_, rates) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    post(
        &app,
        json!({
            "status": "confirmed", "ordered_on": "2026-11-25",
            "customer_id": c["id"], "address_id": c["addresses"][0]["id"],
            "tax_details": { "mode": "rate", "rate_id": rates[0]["id"] },
            "items": [{ "description": "Dragon", "quantity": 1, "unit_price": 100 }]
        }),
    )
    .await;
    let r = report(&app, "2026-11-01", "2026-11-30").await;
    let places = currency(&r, "USD")["places"].as_array().unwrap().clone();
    let tx = places
        .iter()
        .find(|p| {
            p["region"]
                .as_str()
                .is_some_and(|r| r.eq_ignore_ascii_case("TX"))
        })
        .unwrap_or_else(|| panic!("{places:?}"));
    assert_eq!(tx["country"], "US", "{tx}");
    assert_eq!(amount(&tx["taxed"]), 100.0);
    assert_eq!(amount(&tx["tax"]), 8.25);
    assert_eq!(tx["orders"], 1);
}
