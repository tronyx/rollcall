//! WooCommerce: reading a store's orders (against a stand-in for one) into
//! orders here.

use super::*;
use axum::{
    Json, Router,
    extract::{Query as UrlQuery, State as UrlState},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Fake {
    orders: Vec<Value>,
    asked: Vec<HashMap<String, String>>,
    /// Orders on a page, when fewer than asked.
    page: Option<usize>,
}

type Shared = Arc<Mutex<Fake>>;

async fn orders(
    UrlState(fake): UrlState<Shared>,
    UrlQuery(query): UrlQuery<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let key = format!("Basic {}", STANDARD.encode("ck_good:cs_good"));
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(key.as_str()) {
        let no = json!({ "code": "woocommerce_rest_cannot_view", "message": "Not for you." });
        return (StatusCode::UNAUTHORIZED, Json(no)).into_response();
    }
    let mut f = fake.lock().unwrap();
    let page: usize = query.get("page").map_or(1, |p| p.parse().unwrap());
    f.asked.push(query);
    let size = f.page.unwrap_or(100);
    let some: Vec<Value> = f
        .orders
        .iter()
        .skip((page - 1) * size)
        .take(size)
        .cloned()
        .collect();
    let pages = f.orders.len().div_ceil(size).to_string();
    ([("x-wp-totalpages", pages)], Json(some)).into_response()
}

async fn fake_store() -> (Shared, String) {
    rollcall::woo::allow_http();
    let fake: Shared = Default::default();
    let app = Router::new()
        .route("/wp-json/wc/v3/orders", get(orders))
        .route(
            "/wp-json/",
            get(|| async { Json(json!({ "name": "Sam's Store" })) }),
        )
        .route(
            "/old/wp-json/wc/v3/orders",
            get(|| async { Redirect::permanent("https://new.example/wp-json/wc/v3/orders") }),
        )
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, format!("http://{addr}"))
}

fn contact(line1: &str) -> Value {
    json!({
        "first_name": "Robin", "last_name": "Buyer", "company": "",
        "address_1": line1, "address_2": "", "city": "Springfield", "state": "IL",
        "postcode": "62701", "country": "US", "email": "robin@example.com", "phone": "555-0100",
    })
}

fn sale(id: i64, status: &str, paid: bool) -> Value {
    json!({
        "id": id,
        "number": id.to_string(),
        "status": status,
        "currency": "USD",
        "date_created": "2026-12-01T20:00:00",
        "date_modified_gmt": "2026-12-02T02:00:00",
        "date_paid": if paid { json!("2026-12-01T20:01:00") } else { Value::Null },
        "date_completed_gmt": if status == "completed" { json!("2026-12-04T10:00:00") } else { Value::Null },
        "discount_total": "3.00",
        "shipping_total": "5.00",
        "total_tax": "2.49",
        "total": "34.49",
        "customer_id": 7,
        "customer_note": "Blue please",
        "payment_method_title": "Card",
        "billing": contact("9 Bill Rd"),
        "shipping": contact("1 Main St"),
        "line_items": [
            {
                "name": "Dragon - Large", "product_id": 11, "variation_id": 12, "quantity": 2,
                "subtotal": "20.00", "total": "18.00", "sku": "DRG-1",
                "meta_data": [
                    { "key": "size", "display_key": "Size", "display_value": "Large" },
                    { "key": "engraving", "display_key": "Engraving", "display_value": "<p>Robin</p>" },
                    { "key": "_x", "display_key": "_x", "display_value": "1" },
                    { "key": "odd", "display_key": "Odd", "display_value": { "a": 1 } },
                ],
            },
            { "name": "Keychain", "product_id": 0, "quantity": 1, "subtotal": "10.00", "sku": "" },
        ],
        "shipping_lines": [{ "method_id": "flat_rate" }],
        "fee_lines": [],
    })
}

async fn connect(app: &Router, url: &str) -> (StatusCode, Value) {
    let body = json!({ "store_url": url, "consumer_key": "ck_good", "consumer_secret": "cs_good" });
    call(app, Method::PUT, "/orders/woocommerce", Some(body)).await
}

/// Reads the store: how many came in and moved on.
async fn read(app: &Router) -> (u64, u64) {
    let (status, r) = call(app, Method::POST, "/orders/woocommerce/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["status"]["last_error"], Value::Null);
    (r["added"].as_u64().unwrap(), r["updated"].as_u64().unwrap())
}

async fn all(app: &Router) -> Vec<Value> {
    let (_, l) = call(app, Method::GET, "/orders", None).await;
    let mut l = l.as_array().unwrap().clone();
    l.sort_by_key(|o| o["number"].as_i64());
    l
}

#[tokio::test]
async fn a_store_is_saved_once_its_key_works() {
    let (_, base) = fake_store().await;
    let app = app(test_db().await).await;
    let (_, s) = call(&app, Method::GET, "/orders/woocommerce", None).await;
    assert_eq!(s["connected"], false);
    let (status, _) = call(&app, Method::POST, "/orders/woocommerce/sync", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let put = async |body: Value| call(&app, Method::PUT, "/orders/woocommerce", Some(body)).await;
    let (status, e) =
        put(json!({ "store_url": base, "consumer_key": "ck_bad", "consumer_secret": "cs_bad" }))
            .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let said = e["error"]["message"].as_str().unwrap();
    assert!(
        said.contains("refused the key") && said.contains("Not for you."),
        "{said}"
    );
    // The key isn't sent along to wherever an address leads.
    let (status, e) = connect(&app, &format!("{base}/old")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("https://new.example"),
        "{e}"
    );
    let (_, s) = call(&app, Method::GET, "/orders/woocommerce", None).await;
    assert_eq!(s["connected"], false);

    let (status, s) = connect(&app, &format!("{base}/")).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["store_url"], base.as_str());
    assert_eq!(s["store_name"], "Sam's Store");
    assert_eq!(s["key_ending"], "ck_good");
    assert_eq!(s["connected"], true);
    assert!(!s.to_string().contains("cs_"), "{s}");

    // The saved key stays for its own store, and for no other.
    let (status, s) = put(json!({ "store_url": base, "auto_sync": false })).await;
    assert_eq!((status, &s["auto_sync"]), (StatusCode::OK, &json!(false)));
    let (status, _) = put(json!({ "store_url": "https://elsewhere.example" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = put(json!({ "store_url": base, "consumer_key": "ck_other" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(&app, Method::DELETE, "/orders/woocommerce", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, s) = call(&app, Method::GET, "/orders/woocommerce", None).await;
    assert_eq!(s["connected"], false);
}

#[tokio::test]
async fn store_orders_come_in_once_and_move_on() {
    let (fake, base) = fake_store().await;
    let app = app(test_db().await).await;
    assert_eq!(connect(&app, &base).await.0, StatusCode::OK);

    // Paid, paid on delivery and completed ones come in. One waiting for its
    // payment, or cancelled, doesn't.
    let mut guest = sale(105, "processing", true);
    guest["customer_id"] = json!(0);
    guest["shipping_lines"] = json!([{ "method_id": "local_pickup" }]);
    fake.lock().unwrap().page = Some(2);
    fake.lock().unwrap().orders = vec![
        sale(101, "processing", true),
        sale(102, "processing", false),
        sale(103, "completed", true),
        sale(104, "pending", false),
        guest,
        sale(106, "cancelled", true),
    ];
    assert_eq!(read(&app).await, (4, 0));
    {
        let f = fake.lock().unwrap();
        // The first asked is the try when the store was saved.
        let pages: Vec<_> = f.asked[1..].iter().map(|a| a["page"].as_str()).collect();
        assert_eq!(pages, ["1", "2", "3"]);
        assert_eq!(f.asked[1]["dates_are_gmt"], "true");
        assert!(!f.asked[1]["_fields"].contains("meta_data"));
    }
    let l = all(&app).await;
    let numbers: Vec<_> = l
        .iter()
        .map(|o| o["external_ref"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, ["101", "102", "103", "105"]);
    let o = &l[0];
    assert_eq!(o["source"], "WooCommerce");
    assert_eq!(o["status"], "confirmed");
    assert_eq!(o["ordered_on"], "2026-12-01");
    assert_eq!(o["notes"], "Blue please");
    assert_eq!((&o["total"], &o["discount"]), (&json!(34.49), &json!(3.0)));
    assert_eq!((&o["tax"], &o["shipping"]), (&json!(2.49), &json!(5.0)));
    assert_eq!(o["tax_collected_by"], "seller");
    assert_eq!(o["balance"], 0.0);
    assert_eq!(o["payments"][0]["paid_on"], "2026-12-01");
    assert_eq!(
        o["items"][0]["description"],
        "Dragon - Large (Engraving: Robin)"
    );
    assert_eq!(o["items"][0]["unit_price"], 10.0);
    assert_eq!(o["items"][0]["sku"], "DRG-1");
    assert_eq!(o["items"][0]["from_listing"], true);
    assert_eq!(o["items"][1]["from_listing"], false);
    assert_eq!(
        (&l[1]["status"], &l[1]["balance"]),
        (&json!("confirmed"), &json!(34.49))
    );
    assert_eq!(l[2]["status"], "shipped");
    assert!(
        l[2]["shipped_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-04"),
        "{}",
        l[2]
    );
    assert_eq!(l[3]["delivery_method"], "pickup");
    // One customer, a guest with their email included, and two addresses.
    let (_, people) = call(&app, Method::GET, "/customers", None).await;
    assert_eq!(people.as_array().unwrap().len(), 1, "{people}");
    assert_eq!(people[0]["name"], "Robin Buyer");
    let at = |id: &Value| {
        let a = people[0]["addresses"].as_array().unwrap();
        a.iter().find(|a| a["id"] == *id).unwrap()["line1"].clone()
    };
    assert_eq!(people[0]["addresses"].as_array().unwrap().len(), 2);
    assert_eq!(at(&o["address_id"]), "1 Main St");
    assert_eq!(at(&o["billing_address_id"]), "9 Bill Rd");

    // Nothing new changes nothing, and it reads on from the newest change.
    assert_eq!(read(&app).await, (0, 0));
    let after = fake.lock().unwrap().asked.last().unwrap()["modified_after"].clone();
    assert_eq!(after, "2026-12-02T01:55:00");

    // Completed, paid and completed, cancelled, and picked up.
    let id = |n: usize| l[n]["id"].as_str().unwrap().to_string();
    fake.lock().unwrap().orders = vec![
        sale(101, "refunded", true),
        sale(102, "completed", true),
        sale(103, "completed", true),
        sale(105, "completed", true),
    ];
    assert_eq!(read(&app).await, (0, 3));
    let now = all(&app).await;
    let statuses: Vec<_> = now.iter().map(|o| o["status"].as_str().unwrap()).collect();
    assert_eq!(statuses, ["cancelled", "shipped", "shipped", "completed"]);
    assert_eq!(now[1]["balance"], 0.0);
    assert_eq!(now[1]["payments"][0]["method"], "Card");
    let (_, h) = call(
        &app,
        Method::GET,
        &format!("/orders/{}/history", id(1)),
        None,
    )
    .await;
    assert_eq!(h[0]["via"], "WooCommerce", "{h}");

    // One moved back here stays there while the store says nothing new.
    let back = format!("/orders/{}/status", id(1));
    call(
        &app,
        Method::POST,
        &back,
        Some(json!({ "status": "ready" })),
    )
    .await;
    assert_eq!(read(&app).await, (0, 0));
    assert_eq!(all(&app).await[1]["status"], "ready");
}

#[tokio::test]
async fn another_stores_order_with_the_same_number_is_another_order() {
    let (fake, base) = fake_store().await;
    let (other, other_base) = fake_store().await;
    let app = app(test_db().await).await;
    fake.lock().unwrap().orders = vec![sale(101, "processing", true)];
    let mut theirs = sale(101, "processing", true);
    theirs["date_created"] = json!("2026-12-20T10:00:00");
    // The same order, at the address the store has moved to.
    let mut moved = sale(300, "processing", true);
    moved["number"] = json!("101");
    other.lock().unwrap().orders = vec![theirs, moved];
    assert_eq!(connect(&app, &base).await.0, StatusCode::OK);
    assert_eq!(read(&app).await, (1, 0));
    assert_eq!(connect(&app, &other_base).await.0, StatusCode::OK);
    assert_eq!(read(&app).await, (1, 0));
    assert_eq!(all(&app).await.len(), 2);
}

#[tokio::test]
async fn an_order_that_cant_come_in_holds_up_no_other() {
    let (fake, base) = fake_store().await;
    let app = app(test_db().await).await;
    let mut odd = sale(101, "processing", true);
    odd["line_items"] = json!("none");
    fake.lock().unwrap().orders = vec![odd, sale(102, "processing", true)];
    assert_eq!(connect(&app, &base).await.0, StatusCode::OK);
    let (status, r) = call(&app, Method::POST, "/orders/woocommerce/sync", None).await;
    assert_eq!((status, &r["added"]), (StatusCode::OK, &json!(1)), "{r}");
    let said = r["status"]["last_error"].as_str().unwrap();
    assert!(said.contains("order 101 didn't come in"), "{said}");
    // Mended, it comes in: the read didn't go on past it.
    fake.lock().unwrap().orders[0] = sale(101, "processing", true);
    assert_eq!(read(&app).await, (1, 0));
    let after = fake.lock().unwrap().asked.last().unwrap()["modified_after"].clone();
    assert!(after.as_str() < "2026-11-01", "{after}");
}
