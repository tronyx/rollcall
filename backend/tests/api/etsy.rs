//! Etsy: signing in to a shop (against a stand-in for Etsy's servers) and
//! reading its receipts into orders.

use super::*;
use axum::{
    Form, Json, Router,
    extract::{Path as UrlPath, Query as UrlQuery, State as UrlState},
    http::HeaderMap,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Fake {
    /// The PKCE challenge the sign-in page was sent.
    challenge: Option<String>,
    receipts: Vec<Value>,
    /// Every receipts request's query.
    asked: Vec<HashMap<String, String>>,
    tokens_given: u32,
    /// The payments of a receipt, once Etsy has them.
    payments: HashMap<i64, Value>,
    /// Asking for payments fails.
    payments_down: bool,
}

type Shared = Arc<Mutex<Fake>>;

fn signed(h: &HeaderMap) -> bool {
    h.get("x-api-key").and_then(|v| v.to_str().ok()) == Some("abc123:s3cret")
        && h.get("authorization")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|a| a.starts_with("Bearer 77."))
}

async fn token(
    UrlState(fake): UrlState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let mut f = fake.lock().unwrap();
    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("abc123:s3cret") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Invalid API key" })),
        );
    }
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if form.get("code").map(String::as_str) != Some("the-code")
                || f.challenge.as_deref() != Some(challenge.as_str())
                || form.get("client_id").map(String::as_str) != Some("abc123")
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid_grant" })),
                );
            }
        }
        Some("refresh_token") => {}
        _ => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "bad" }))),
    }
    f.tokens_given += 1;
    (
        StatusCode::OK,
        Json(json!({
            "access_token": format!("77.access{}", f.tokens_given),
            "token_type": "Bearer",
            "expires_in": 3600,
            "refresh_token": "77.refresh",
        })),
    )
}

async fn me(headers: HeaderMap) -> (StatusCode, Json<Value>) {
    if !signed(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "no" })));
    }
    (
        StatusCode::OK,
        Json(json!({ "user_id": 77, "shop_id": 555 })),
    )
}

async fn shop(UrlPath(id): UrlPath<i64>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    if !signed(&headers) || id != 555 {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no shop" })));
    }
    (
        StatusCode::OK,
        Json(json!({ "shop_id": 555, "shop_name": "SamsPrints" })),
    )
}

async fn receipts(
    UrlState(fake): UrlState<Shared>,
    UrlPath(id): UrlPath<i64>,
    UrlQuery(query): UrlQuery<HashMap<String, String>>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if !signed(&headers) || id != 555 {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "no" })));
    }
    let mut f = fake.lock().unwrap();
    f.asked.push(query);
    let results = f.receipts.clone();
    (
        StatusCode::OK,
        Json(json!({ "count": results.len(), "results": results })),
    )
}

async fn payments(
    UrlState(fake): UrlState<Shared>,
    UrlPath((id, receipt)): UrlPath<(i64, i64)>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if !signed(&headers) || id != 555 {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "no" })));
    }
    let f = fake.lock().unwrap();
    if f.payments_down {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "resting" })),
        );
    }
    let results: Vec<Value> = f.payments.get(&receipt).cloned().into_iter().collect();
    (
        StatusCode::OK,
        Json(json!({ "count": results.len(), "results": results })),
    )
}

fn money(cents: i64) -> Value {
    json!({ "amount": cents, "divisor": 100, "currency_code": "USD" })
}

fn receipt(id: i64, buyer: i64, shipped: bool) -> Value {
    json!({
        "receipt_id": id,
        "buyer_user_id": buyer,
        "buyer_email": null,
        "name": "Robin Buyer",
        "first_line": "1 Main St",
        "second_line": "Apt 2",
        "city": "Springfield",
        "state": "IL",
        "zip": "62701",
        "country_iso": "US",
        "status": if shipped { "Completed" } else { "Paid" },
        "is_paid": true,
        "is_shipped": shipped,
        "message_from_buyer": "Blue please",
        "grandtotal": money(3449),
        "subtotal": money(3000),
        "total_shipping_cost": money(500),
        "total_tax_cost": money(249),
        "total_vat_cost": money(0),
        "discount_amt": money(300),
        "gift_wrap_price": money(0),
        "created_timestamp": 1_765_000_000,
        "updated_timestamp": 1_765_000_000 + id,
        "transactions": [
            {
                "title": "Articulated dragon",
                "listing_id": 777,
                "quantity": 2,
                "price": money(1000),
                "sku": " DRG-1 ",
                "variations": [
                    { "property_id": 513, "formatted_name": "Size", "formatted_value": "Large" },
                    { "property_id": 200, "formatted_name": "Color", "formatted_value": "Blue" },
                    { "property_id": 54, "formatted_name": "Personalization",
                      "formatted_value": "Robin" },
                ],
                "expected_ship_date": 1_765_300_000,
            },
            { "title": "Keychain", "quantity": 1, "price": money(1000), "variations": [] },
        ],
        "shipments": if shipped {
            json!([{ "carrier_name": "usps", "tracking_code": "9400100000000000000000" }])
        } else {
            json!([])
        },
    })
}

async fn fake_etsy() -> (Shared, String) {
    let fake: Shared = Default::default();
    let app = Router::new()
        .route("/v3/public/oauth/token", post(token))
        .route("/v3/application/users/me", get(me))
        .route("/v3/application/shops/{id}", get(shop))
        .route("/v3/application/shops/{id}/receipts", get(receipts))
        .route(
            "/v3/application/shops/{id}/receipts/{receipt}/payments",
            get(payments),
        )
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, format!("http://{addr}"))
}

fn query_of(url: &str) -> HashMap<String, String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

#[tokio::test]
async fn etsy_orders_come_in_once_and_move_on() {
    let (fake, base) = fake_etsy().await;
    rollcall::etsy::use_servers(&base, "https://etsy.test/oauth/connect");
    let pool = test_db().await;
    let app = app(pool.clone()).await;

    // Nothing yet.
    let (_, s) = call(&app, Method::GET, "/orders/etsy", None).await;
    assert_eq!(s["connected"], false);
    assert_eq!(s["keystring"], Value::Null);
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/etsy/connect",
        Some(json!({ "redirect_uri": "https://rollcall.example/etsy" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The app: a keystring needs its secret.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/orders/etsy",
        Some(json!({ "keystring": "abc123" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, s) = call(
        &app,
        Method::PUT,
        "/orders/etsy",
        Some(json!({ "keystring": " abc123 ", "shared_secret": "s3cret" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["keystring"], "abc123");
    assert_eq!(s["has_secret"], true);
    assert_eq!(s["connected"], false);
    assert_eq!(s.get("shared_secret"), None);

    // Signing in: the address carries the app and a PKCE challenge.
    let (status, c) = call(
        &app,
        Method::POST,
        "/orders/etsy/connect",
        Some(json!({ "redirect_uri": "https://rollcall.example/etsy" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    let url = c["url"].as_str().unwrap();
    assert!(url.starts_with("https://etsy.test/oauth/connect?"), "{url}");
    let q = query_of(url);
    assert_eq!(q["client_id"], "abc123");
    assert_eq!(q["redirect_uri"], "https://rollcall.example/etsy");
    assert_eq!(q["scope"], "transactions_r");
    assert_eq!(q["code_challenge_method"], "S256");
    fake.lock().unwrap().challenge = Some(q["code_challenge"].clone());

    // A state Rollcall didn't make is refused.
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/etsy/callback",
        Some(json!({ "code": "the-code", "state": "made-up" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, s) = call(
        &app,
        Method::POST,
        "/orders/etsy/callback",
        Some(json!({ "code": "the-code", "state": q["state"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["connected"], true);
    assert_eq!(s["shop_name"], "SamsPrints");
    assert_eq!(s["shop_id"], "555");
    // A state is good once.
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/etsy/callback",
        Some(json!({ "code": "the-code", "state": q["state"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A paid receipt becomes a confirmed, paid order, with its buyer and
    // their address.
    fake.lock().unwrap().receipts = vec![receipt(9001, 42, false)];
    let (status, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(1), Some(0))
    );
    assert!(r["status"]["synced_at"].is_string());
    assert_eq!(r["status"]["last_error"], Value::Null);
    // The first read goes back 90 days.
    let first = fake.lock().unwrap().asked[0].clone();
    let since: i64 = first["min_last_modified"].parse().unwrap();
    let ago = chrono::Utc::now().timestamp() - since;
    assert!((89 * 86_400..91 * 86_400).contains(&ago), "{ago}");

    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    let o = &list[0];
    assert_eq!(o["source"], "Etsy");
    assert_eq!(o["external_ref"], "9001");
    assert_eq!(o["status"], "confirmed");
    assert_eq!(o["delivery_method"], "ship");
    assert_eq!(o["currency"], "USD");
    assert_eq!(o["notes"], "Blue please");
    assert_eq!(o["due_date"], "2025-12-09");
    // Ordered the day of the receipt, not the day it came in.
    assert_eq!(o["ordered_on"], "2025-12-06");
    // Its history says Etsy brought it in, not an account.
    let (_, h) = call(
        &app,
        Method::GET,
        &format!("/orders/{}/history", o["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(h[0]["action"], "created", "{h}");
    assert_eq!(h[0]["via"], "Etsy");
    assert_eq!(h[0]["actor_id"], Value::Null);
    let items = o["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0]["description"],
        "Articulated dragon (Size: Large, Color: Blue, Personalization: Robin)"
    );
    assert_eq!(items[0]["quantity"], 2);
    assert_eq!(items[0]["unit_price"], 10.0);
    assert_eq!(items[0]["sku"], "DRG-1");
    assert_eq!(items[0]["notes"], Value::Null);
    assert_eq!(items[1]["sku"], Value::Null);
    // Which listing and options it was, without what the buyer typed; none
    // for a sale that doesn't say its listing.
    let from: Vec<(Option<String>,)> = pool
        .all(rollcall::db::q(
            "SELECT source_item FROM order_items ORDER BY sort_order",
        ))
        .await
        .unwrap();
    assert_eq!(
        from,
        vec![(Some("777|color: blue|size: large".into()),), (None,)]
    );
    assert_eq!(o["discount"], 3.0);
    assert_eq!(o["shipping"], 5.0);
    assert_eq!(o["tax"], 2.49);
    assert_eq!(o["total"], 34.49);
    // Sold to the US, Etsy collected the sales tax: the shop owes none of it.
    assert_eq!(o["tax_collected_by"], "marketplace", "{o}");
    assert!(o["paid_at"].is_string(), "{o}");
    assert_eq!(o["balance"], 0.0);
    let order_id = o["id"].as_str().unwrap().to_string();
    let customer_id = o["customer_id"].as_str().unwrap().to_string();
    let (_, customer) = call(
        &app,
        Method::GET,
        &format!("/customers/{customer_id}"),
        None,
    )
    .await;
    assert_eq!(customer["name"], "Robin Buyer");
    let a = &customer["addresses"][0];
    assert_eq!(a["label"], "Etsy");
    assert_eq!(a["recipient"], Value::Null);
    assert_eq!(a["line1"], "1 Main St");
    assert_eq!(a["postal_code"], "62701");
    assert_eq!(o["address_id"], a["id"]);

    // Reading again changes nothing, and starts from the newest change.
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(0), Some(0))
    );
    let second = fake.lock().unwrap().asked[1].clone();
    let since: i64 = second["min_last_modified"].parse().unwrap();
    assert_eq!(since, 1_765_000_000 + 9001 - 300);

    // Shipped on Etsy: the order moves on with its tracking, even while it
    // is being assembled here, and ships though it was set to be picked
    // up. The buyer's next order finds them, at the same address.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{order_id}/status"),
        Some(json!({ "status": "assembling" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    pool.run(rollcall::db::q(
        "UPDATE orders SET delivery_method = 'pickup'",
    ))
    .await
    .unwrap();
    fake.lock().unwrap().receipts = vec![receipt(9001, 42, true), receipt(9002, 42, false)];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(1), Some(1))
    );
    let (_, o) = call(&app, Method::GET, &format!("/orders/{order_id}"), None).await;
    assert_eq!(o["status"], "shipped");
    assert_eq!(o["delivery_method"], "ship");
    assert_eq!(o["carrier"], "usps");
    assert_eq!(o["tracking"], "9400100000000000000000");
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    let newer = list
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["external_ref"] == "9002")
        .unwrap()
        .clone();
    assert_eq!(newer["customer_id"], customer_id.as_str());
    let (_, customer) = call(
        &app,
        Method::GET,
        &format!("/customers/{customer_id}"),
        None,
    )
    .await;
    assert_eq!(customer["addresses"].as_array().unwrap().len(), 1);

    // Cancelled on Etsy: so is the order. An unpaid receipt doesn't come in.
    let mut cancelled = receipt(9002, 42, false);
    cancelled["status"] = json!("Canceled");
    let mut unpaid = receipt(9003, 43, false);
    unpaid["is_paid"] = json!(false);
    fake.lock().unwrap().receipts = vec![cancelled, unpaid];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(0), Some(1))
    );
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|o| o["external_ref"] == "9002" && o["status"] == "cancelled")
    );

    // The same street and ZIP code is another address when the flat
    // differs, and so is the same flat for someone else: a gift.
    let mut flat = receipt(9004, 42, false);
    flat["second_line"] = json!("Apt 5");
    let mut gift = receipt(9005, 42, false);
    gift["name"] = json!("Sam Friend");
    let mut again = receipt(9006, 42, false);
    again["first_line"] = json!(" 1 MAIN ST ");
    fake.lock().unwrap().receipts = vec![flat, gift, again];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(3), Some(0))
    );
    let (_, customer) = call(
        &app,
        Method::GET,
        &format!("/customers/{customer_id}"),
        None,
    )
    .await;
    let addresses = customer["addresses"].as_array().unwrap();
    assert_eq!(addresses.len(), 3, "{customer}");
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    let address_of = |r: &str| {
        let o = list
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["external_ref"] == r)
            .unwrap();
        addresses
            .iter()
            .find(|a| a["id"] == o["address_id"])
            .unwrap()
            .clone()
    };
    assert_eq!(address_of("9004")["line2"], "Apt 5");
    assert_eq!(address_of("9004")["recipient"], Value::Null);
    assert_eq!(address_of("9005")["line2"], "Apt 2");
    assert_eq!(address_of("9005")["recipient"], "Sam Friend");
    // Only spacing and capitals differ: the first address again.
    assert_eq!(address_of("9006")["id"], address_of("9001")["id"]);

    // A new buyer whose email is a customer's added here is that customer,
    // not a second one; their next order finds them by their Etsy id.
    let (_, hand) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Jordan Lee", "email": "jordan@example.com" })),
    )
    .await;
    let mut by_email = receipt(9007, 77, false);
    by_email["buyer_email"] = json!(" Jordan@Example.com ");
    let mut next = receipt(9008, 77, false);
    next["buyer_email"] = Value::Null;
    fake.lock().unwrap().receipts = vec![by_email, next];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(r["added"].as_u64(), Some(2), "{r}");
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    for r in ["9007", "9008"] {
        let o = list
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["external_ref"] == r)
            .unwrap();
        assert_eq!(o["customer_id"], hand["id"], "{r}");
    }

    // Moved back from Shipped here, an order stays put while Etsy still
    // says shipped: only a change on Etsy moves it on.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{order_id}/status"),
        Some(json!({ "status": "printing" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut shipped = receipt(9001, 42, true);
    shipped["updated_timestamp"] = json!(1_765_100_000);
    fake.lock().unwrap().receipts = vec![shipped];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(0), Some(0))
    );
    let (_, o) = call(&app, Method::GET, &format!("/orders/{order_id}"), None).await;
    assert_eq!(o["status"], "printing");
    // Cancelled on Etsy afterwards, it is a change, and it moves on.
    let mut cancelled = receipt(9001, 42, true);
    cancelled["status"] = json!("Canceled");
    fake.lock().unwrap().receipts = vec![cancelled];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(r["updated"].as_u64(), Some(1));
    let (_, o) = call(&app, Method::GET, &format!("/orders/{order_id}"), None).await;
    assert_eq!(o["status"], "cancelled");

    // Archived here, reading its receipt again leaves it as it is.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{order_id}/archive"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    fake.lock().unwrap().receipts = vec![receipt(9001, 42, true)];
    let (_, r) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(
        (r["added"].as_u64(), r["updated"].as_u64()),
        (Some(0), Some(0))
    );
    let (_, o) = call(&app, Method::GET, &format!("/orders/{order_id}"), None).await;
    assert_ne!(o["archived_at"], Value::Null);

    let more = items_find_their_products(&app, &fake).await + fees_come_along(&app, &fake).await;

    // Another app forgets the shop; removing it all keeps the orders.
    let (_, s) = call(
        &app,
        Method::PUT,
        "/orders/etsy",
        Some(json!({ "keystring": "zzz999", "shared_secret": "x" })),
    )
    .await;
    assert_eq!(s["connected"], false);
    assert_eq!(s["shop_name"], Value::Null);
    let (status, _) = call(&app, Method::POST, "/orders/etsy/sync", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&app, Method::DELETE, "/orders/etsy", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, s) = call(&app, Method::GET, "/orders/etsy", None).await;
    assert_eq!(s["keystring"], Value::Null);
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    // The archived one too.
    assert_eq!(list.as_array().unwrap().len(), 7 + more);
}

/// Part of the test above too: what Etsy kept of an order goes on its
/// payment. Gives how many orders it added.
async fn fees_come_along(app: &Router, fake: &Shared) -> usize {
    let etsy = async |body: Value| call(app, Method::PUT, "/orders/etsy", Some(body)).await;
    for bad in [json!({ "fee_pct": 101 }), json!({ "fee_item": -1 })] {
        let mut body = json!({ "keystring": "abc123" });
        body.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert_eq!(etsy(body).await.0, StatusCode::BAD_REQUEST);
    }
    etsy(json!({ "keystring": "abc123", "fee_pct": 6.5, "fee_item": 0.2 })).await;
    // Saving something else keeps them, and the sign-in.
    let (_, s) = etsy(json!({ "keystring": "abc123", "auto_sync": false })).await;
    assert_eq!((&s["fee_pct"], &s["fee_item"]), (&json!(6.5), &json!(0.2)));
    assert_eq!(s["connected"], true);

    let sync = async |receipts: Vec<Value>| {
        fake.lock().unwrap().receipts = receipts;
        let (status, r) = call(app, Method::POST, "/orders/etsy/sync", None).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        r
    };
    let order = async |reference: &str| {
        let (_, list) = call(app, Method::GET, "/orders", None).await;
        list.as_array()
            .unwrap()
            .iter()
            .find(|o| o["external_ref"] == reference)
            .unwrap()
            .clone()
    };
    let kept = |cents: i64| json!({ "amount_gross": money(3449), "amount_fees": money(cents) });

    // The items less the discount, and shipping, come to 32: 6.5% of that is
    // 2.08, three items are 0.60, and the processing fee is what Etsy says.
    fake.lock().unwrap().payments.insert(9201, kept(128));
    sync(vec![receipt(9201, 42, false)]).await;
    let o = order("9201").await;
    assert_eq!(o["payments"][0]["fee"], 3.96, "{o}");
    assert_eq!(o["fees"], 3.96);
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let (_, h) = call(app, Method::GET, &format!("{path}/history"), None).await;
    assert_eq!(h[0]["via"], "Etsy", "{h}");
    assert_eq!(h[0]["changes"]["fee"], json!([null, 3.96]));

    // While Etsy names no payment, your rates alone; then all of it, though
    // the receipt itself didn't change. One corrected by hand stays.
    sync(vec![receipt(9202, 42, false), receipt(9203, 42, false)]).await;
    let (late, typed) = (order("9202").await, order("9203").await);
    assert_eq!(late["fees"], 2.68);
    let (status, _) = call(
        app,
        Method::PUT,
        &format!(
            "/orders/{}/payments/{}/fee",
            typed["id"].as_str().unwrap(),
            typed["payments"][0]["id"].as_str().unwrap()
        ),
        Some(json!({ "fee": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Asking in vain leaves the order as it was, for whoever has it open.
    sync(vec![]).await;
    assert_eq!(order("9202").await["version"], late["version"]);
    {
        let mut f = fake.lock().unwrap();
        f.payments.insert(9202, kept(128));
        f.payments.insert(9203, kept(128));
    }
    sync(vec![]).await;
    assert_eq!(order("9202").await["fees"], 3.96);
    assert_eq!(order("9203").await["fees"], 5.0);

    // Fees that can't be read keep no order out, and are read the next time.
    {
        let mut f = fake.lock().unwrap();
        f.payments.insert(9204, kept(128));
        f.payments_down = true;
    }
    let r = sync(vec![receipt(9204, 42, false)]).await;
    assert_eq!(r["added"].as_u64(), Some(1));
    let why = r["status"]["last_error"].as_str().unwrap();
    assert!(why.contains("resting"), "{why}");
    assert_eq!(order("9204").await["fees"], 0.0);
    fake.lock().unwrap().payments_down = false;
    let r = sync(vec![]).await;
    assert_eq!(r["status"]["last_error"], Value::Null);
    assert_eq!(order("9204").await["fees"], 3.96);
    4
}

/// Part of the test above, since one fake Etsy serves the whole process:
/// items are sold from the product with their SKU, or the one remembered
/// for their listing and options. Gives how many orders it added.
async fn items_find_their_products(app: &Router, fake: &Shared) -> usize {
    // One receipt of one item, read in; its order.
    let sold = async |id: i64, sku: Option<&str>, color: &str| {
        let reference = id.to_string();
        let mut r = receipt(id, 42, false);
        r["transactions"] = json!([{
            "title": "Dragon, shiny", "listing_id": 888, "quantity": 12, "price": money(900),
            "sku": sku,
            "variations": [{ "property_id": 200, "formatted_name": "Color",
                             "formatted_value": color }]
        }]);
        fake.lock().unwrap().receipts = vec![r];
        let (_, r) = call(app, Method::POST, "/orders/etsy/sync", None).await;
        assert_eq!(r["added"].as_u64(), Some(1), "{r}");
        let (_, list) = call(app, Method::GET, "/orders", None).await;
        list.as_array()
            .unwrap()
            .iter()
            .find(|o| o["external_ref"] == reference.as_str())
            .unwrap()
            .clone()
    };
    let (_, spool) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 1000.0)),
    )
    .await;
    let (status, p) = call(
        app,
        Method::POST,
        "/products",
        Some(json!({ "name": "Dragon", "plates": 3, "options": [
            { "name": "Blue", "sku": "SHINY-1", "price": 12, "filament_id": spool["filament_id"],
              "quantity_prices": [{ "from": 10, "price": 7 }] },
            { "name": "Red", "price": 13 }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let (blue, red) = (&p["options"][0]["id"], &p["options"][1]["id"]);

    // Its SKU finds it, in any case. Etsy's name and price stay.
    let o = sold(9101, Some(" shiny-1 "), "Blue").await;
    let item = &o["items"][0];
    assert_eq!(&item["product_option_id"], blue, "{item}");
    assert_eq!(item["filament_id"], spool["filament_id"]);
    assert_eq!(item["plates"], 3);
    assert_eq!(item["description"], "Dragon, shiny (Color: Blue)");
    assert_eq!(item["unit_price"], 9.0);
    assert_eq!(item["from_listing"], true);
    assert_eq!(item["remembered_option_id"], Value::Null);

    // Without a SKU it's nobody's, until its product is picked and
    // remembered.
    let o = sold(9102, None, "Red").await;
    assert_eq!(o["items"][0]["product_option_id"], Value::Null);
    let save = async |o: &Value, change: Value| {
        let i = &o["items"][0];
        let mut line = json!({ "id": i["id"], "description": i["description"], "unit_price": 9 });
        line.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        call(
            app,
            Method::PUT,
            &format!("/orders/{}", o["id"].as_str().unwrap()),
            Some(json!({ "source": "Etsy", "external_ref": o["external_ref"], "items": [line] })),
        )
        .await
    };
    let (status, _) = save(&o, json!({ "remember_product": true })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, saved) = save(
        &o,
        json!({ "product_option_id": red, "remember_product": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(&saved["items"][0]["remembered_option_id"], red);

    // The same listing in the same color, though its SKU is another's.
    let next = sold(9103, Some("SHINY-1"), "Red").await;
    assert_eq!(&next["items"][0]["product_option_id"], red);
    // In another color it's another item.
    let other = sold(9104, None, "Green").await;
    assert_eq!(other["items"][0]["product_option_id"], Value::Null);
    assert_eq!(other["items"][0]["remembered_option_id"], Value::Null);

    // Forgotten, the orders that have it keep it.
    let (_, saved) = save(&next, json!({ "remember_product": false })).await;
    assert_eq!(&saved["items"][0]["product_option_id"], red);
    assert_eq!(saved["items"][0]["remembered_option_id"], Value::Null);
    let last = sold(9105, None, "Red").await;
    assert_eq!(last["items"][0]["product_option_id"], Value::Null);
    5
}
