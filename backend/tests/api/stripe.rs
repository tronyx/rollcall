//! Stripe payment links, made and followed against a stand-in for Stripe.

use super::*;
use axum::{
    Form, Json, Router,
    extract::{Path as UrlPath, Query as UrlQuery, State as UrlState},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rollcall::{db::q, events::Events};
use std::{collections::HashMap, sync::Mutex};
use uuid::Uuid;

type Fields = HashMap<String, String>;

#[derive(Default)]
struct Fake {
    key: String,
    links: Vec<(String, bool, Fields)>,
    sessions: Vec<Value>,
    /// What's refused with a 403, by the end of its path.
    denied: Option<&'static str>,
    /// Answers everything with a 500.
    down: bool,
    asked: usize,
}

type Shared = Arc<Mutex<Fake>>;

fn no(status: u16, message: &str) -> Response {
    let body = json!({ "error": { "type": "invalid_request_error", "message": message } });
    (StatusCode::from_u16(status).unwrap(), Json(body)).into_response()
}

impl Fake {
    fn refuses(&mut self, headers: &HeaderMap, path: &str) -> Option<Response> {
        self.asked += 1;
        assert_eq!(headers["stripe-version"], "2026-12-16.endive");
        let key = format!("Basic {}", STANDARD.encode(format!("{}:", self.key)));
        if headers["authorization"] != key {
            return Some(no(401, "Invalid API Key provided: rk_test_***"));
        }
        if self.down {
            return Some(no(500, "oops"));
        }
        self.denied
            .is_some_and(|d| path.ends_with(d))
            .then(|| no(403, "It needs the 'rak_x' permission."))
    }

    /// Someone pays on the last link.
    fn pay(&mut self, minor: i64, currency: &str) {
        let (link, active, _) = self.links.last_mut().unwrap();
        assert!(*active, "a closed link can't be paid");
        *active = false;
        let n = self.sessions.len();
        self.sessions.push(json!({
            "id": format!("cs_{n}"),
            "payment_link": link,
            "status": "complete",
            "payment_status": "paid",
            "amount_total": minor,
            "currency": currency,
            "payment_intent": {
                "status": "succeeded",
                "latest_charge": {
                    "amount": minor, "amount_refunded": 0, "disputed": false,
                    "created": 1_797_000_000,
                    // The balance is in another currency, at 2 to 1.
                    "balance_transaction": { "amount": minor * 2, "fee": 264, "currency": "xyz" },
                },
            },
        }));
    }
}

async fn list(
    UrlState(fake): UrlState<Shared>,
    UrlPath(what): UrlPath<String>,
    UrlQuery(query): UrlQuery<Fields>,
    headers: HeaderMap,
) -> Response {
    let mut f = fake.lock().unwrap();
    if let Some(r) = f.refuses(&headers, &what) {
        return r;
    }
    if let Some(id) = what.strip_prefix("payment_links/") {
        return match f.links.iter().find(|(l, ..)| l == id) {
            Some(_) => Json(json!({ "id": id })).into_response(),
            None => no(404, "No such payment link"),
        };
    }
    if let Some(id) = what.strip_prefix("checkout/sessions/") {
        assert_eq!(
            query["expand[]"],
            "payment_intent.latest_charge.balance_transaction"
        );
        let s = f.sessions.iter().find(|s| s["id"] == id).unwrap();
        return Json(s.clone()).into_response();
    }
    let found: Vec<Value> = f
        .sessions
        .iter()
        .filter(|s| {
            query
                .get("payment_link")
                .is_some_and(|l| s["payment_link"] == l.as_str())
                && query
                    .get("status")
                    .is_none_or(|q| s["status"] == q.as_str())
        })
        .cloned()
        .collect();
    Json(json!({ "object": "list", "data": found })).into_response()
}

async fn write(
    UrlState(fake): UrlState<Shared>,
    UrlPath(what): UrlPath<String>,
    headers: HeaderMap,
    Form(form): Form<Fields>,
) -> Response {
    let mut f = fake.lock().unwrap();
    if let Some(r) = f.refuses(&headers, &what) {
        return r;
    }
    if what == "payment_links" {
        let id = format!("plink_{}", f.links.len());
        f.links.push((id.clone(), true, form));
        let url = format!("https://buy.stripe.com/test_{id}");
        return Json(json!({ "id": id, "url": url })).into_response();
    }
    if let Some(id) = what.strip_prefix("payment_links/") {
        assert_eq!(form["active"], "false");
        let Some(l) = f.links.iter_mut().find(|(l, ..)| l == id) else {
            return no(404, "No such payment link");
        };
        l.1 = false;
        return Json(json!({ "id": id })).into_response();
    }
    let id = what
        .strip_prefix("checkout/sessions/")
        .and_then(|w| w.strip_suffix("/expire"))
        .unwrap();
    let s = f.sessions.iter_mut().find(|s| s["id"] == id).unwrap();
    s["status"] = json!("expired");
    Json(json!({ "id": id })).into_response()
}

/// A stand-in for Stripe, and a key only it takes.
async fn fake_stripe() -> (Shared, String) {
    let key = format!("rk_test_{}", Uuid::new_v4().simple());
    let fake: Shared = Arc::new(Mutex::new(Fake {
        key: key.clone(),
        ..Fake::default()
    }));
    let app = Router::new()
        .route("/v1/{*what}", get(list).post(write))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    rollcall::stripe::use_server(&key, &format!("http://{addr}"));
    (fake, key)
}

async fn ok(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, v) = call(app, method, path, body).await;
    assert!(status.is_success(), "{path}: {status} {v}");
    v
}

async fn refused(app: &Router, method: Method, path: &str, body: Option<Value>) -> String {
    let (status, v) = call(app, method, path, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {v}");
    v.to_string()
}

/// A shop with a key saved, and a confirmed order of 35.00.
async fn shop() -> (Shared, Db, Router, String) {
    let (fake, key) = fake_stripe().await;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let s = ok(
        &app,
        Method::PUT,
        "/orders/stripe",
        Some(json!({ "secret_key": key })),
    )
    .await;
    assert_eq!(s["connected"], true);
    let order = json!({
        "status": "confirmed",
        "items": [{ "description": "Vase", "unit_price": 35 }],
    });
    let o = ok(&app, Method::POST, "/orders", Some(order)).await;
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    (fake, pool, app, path)
}

async fn make(app: &Router, order: &str) -> Value {
    ok(
        app,
        Method::POST,
        &format!("{order}/stripe-link"),
        Some(json!({})),
    )
    .await
}

async fn check(app: &Router, order: &str) -> Value {
    ok(
        app,
        Method::POST,
        &format!("{order}/stripe-link/check"),
        None,
    )
    .await
}

#[tokio::test]
async fn a_key_is_saved_once_stripe_takes_it() {
    let (fake, key) = fake_stripe().await;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let save = |k: &str| Some(json!({ "secret_key": k }));
    for (wrong, says) in [
        ("sk_live_0123456789abcdef", "restricted key"),
        ("pk_test_0123456789abcdef", "rk_live_ or rk_test_"),
        ("rk_test_short", "whole"),
        ("rk_test_0123456789 abcdef", "whole"),
    ] {
        let said = refused(&app, Method::PUT, "/orders/stripe", save(wrong)).await;
        assert!(said.contains(says), "{said}");
    }
    fake.lock().unwrap().denied = Some("charges");
    let said = refused(&app, Method::PUT, "/orders/stripe", save(&key)).await;
    assert!(said.contains("can't read Charges"), "{said}");
    fake.lock().unwrap().denied = None;

    let s = ok(
        &app,
        Method::PUT,
        "/orders/stripe",
        save(&format!(" {key} ")),
    )
    .await;
    assert_eq!(s["key_ending"], key[key.len() - 4..]);
    assert_eq!((&s["connected"], &s["live"]), (&json!(true), &json!(false)));
    assert!(!s.to_string().contains(&key));

    ok(&app, Method::DELETE, "/orders/stripe", None).await;
    let s = ok(&app, Method::GET, "/orders/stripe", None).await;
    assert_eq!(s["connected"], false);
}

#[tokio::test]
async fn a_paid_link_records_its_payment_and_fee_once() {
    let (fake, pool, app, order) = shop().await;
    let o = make(&app, &order).await;
    let l = &o["stripe_links"][0];
    assert_eq!(l["url"], "https://buy.stripe.com/test_plink_0");
    assert_eq!(
        (&l["state"], &l["asks"]),
        (&json!("open"), &json!("balance"))
    );
    {
        let f = fake.lock().unwrap();
        let form = &f.links[0].2;
        assert_eq!(form["line_items[0][price_data][unit_amount]"], "3500");
        assert_eq!(form["line_items[0][price_data][currency]"], "usd");
        assert_eq!(
            form["line_items[0][price_data][product_data][name]"],
            "Invoice 1"
        );
        assert_eq!(form["restrictions[completed_sessions][limit]"], "1");
    }
    // Asked for again, it's the same one.
    make(&app, &order).await;
    assert_eq!(fake.lock().unwrap().links.len(), 1);
    let o = check(&app, &order).await;
    assert_eq!(o["payments"], json!([]));

    fake.lock().unwrap().pay(3500, "usd");
    let o = check(&app, &order).await;
    assert_eq!(o["balance"], 0.0);
    let p = &o["payments"][0];
    assert_eq!(
        (&p["method"], &p["amount"]),
        (&json!("Stripe"), &json!(35.0))
    );
    // 2.64 of 70.00 in the other currency.
    assert_eq!(p["fee"], 1.32);
    assert_eq!(p["paid_on"], "2026-12-11");
    assert!(p["note"].as_str().unwrap().contains("Test payment"));
    let l = &o["stripe_links"][0];
    assert_eq!((&l["state"], &l["url"]), (&json!("paid"), &Value::Null));
    assert_eq!(l["payment_id"], p["id"]);
    rollcall::stripe::look(&pool, &Events::default())
        .await
        .unwrap();
    let o = check(&app, &order).await;
    assert_eq!(o["payments"].as_array().unwrap().len(), 1);
    let said = refused(
        &app,
        Method::POST,
        &format!("{order}/stripe-link"),
        Some(json!({})),
    )
    .await;
    assert!(said.contains("nothing left to pay"), "{said}");

    // Refunded and disputed there: pointed out, not recorded.
    {
        let mut f = fake.lock().unwrap();
        let c = &mut f.sessions[0]["payment_intent"]["latest_charge"];
        c["amount_refunded"] = json!(1000);
        c["disputed"] = json!(true);
    }
    let o = check(&app, &order).await;
    let l = &o["stripe_links"][0];
    assert_eq!(
        (&l["refunded"], &l["disputed"]),
        (&json!(10.0), &json!(true))
    );
    assert_eq!(o["amount_paid"], 35.0);
}

#[tokio::test]
async fn a_changed_balance_closes_the_link() {
    let (fake, pool, app, order) = shop().await;
    make(&app, &order).await;
    // Someone has the page open.
    fake.lock().unwrap().sessions.push(json!({
        "id": "cs_open", "payment_link": "plink_0", "status": "open", "payment_status": "unpaid",
    }));
    let o = ok(
        &app,
        Method::POST,
        &format!("{order}/payments"),
        Some(json!({ "amount": 5 })),
    )
    .await;
    // It's no longer given out, even before it's closed at Stripe.
    let l = &o["stripe_links"][0];
    assert_eq!((&l["state"], &l["url"]), (&json!("closing"), &Value::Null));
    rollcall::stripe::look(&pool, &Events::default())
        .await
        .unwrap();
    {
        let f = fake.lock().unwrap();
        assert!(!f.links[0].1);
        assert_eq!(f.sessions[0]["status"], "expired");
    }
    let o = make(&app, &order).await;
    assert_eq!(o["stripe_links"][0]["state"], "closed");
    assert_eq!(o["stripe_links"][1]["amount"], 30.0);

    // Closed by hand, and for a cancelled order there's none.
    let o = ok(&app, Method::DELETE, &format!("{order}/stripe-link"), None).await;
    assert_eq!(o["stripe_links"][1]["state"], "closed");
    let cancelled = Some(json!({ "status": "cancelled" }));
    ok(&app, Method::POST, &format!("{order}/status"), cancelled).await;
    let path = format!("{order}/stripe-link");
    let said = refused(&app, Method::POST, &path, Some(json!({}))).await;
    assert!(said.contains("cancelled"), "{said}");
}

#[tokio::test]
async fn a_link_paid_just_before_it_closes_still_counts() {
    let (fake, pool, app, order) = shop().await;
    make(&app, &order).await;
    fake.lock().unwrap().pay(3500, "usd");
    let pay = Some(json!({ "amount": 5 }));
    ok(&app, Method::POST, &format!("{order}/payments"), pay).await;
    rollcall::stripe::look(&pool, &Events::default())
        .await
        .unwrap();
    let o = ok(&app, Method::GET, &order, None).await;
    assert_eq!(o["stripe_links"][0]["state"], "paid");
    assert_eq!(
        (&o["amount_paid"], &o["balance"]),
        (&json!(40.0), &json!(-5.0))
    );
}

#[tokio::test]
async fn a_slow_payment_counts_when_the_money_is_in() {
    let (fake, _, app, order) = shop().await;
    make(&app, &order).await;
    {
        let mut f = fake.lock().unwrap();
        f.pay(3500, "usd");
        f.sessions[0]["payment_status"] = json!("unpaid");
        f.sessions[0]["payment_intent"] = json!({ "status": "processing", "latest_charge": null });
    }
    let o = check(&app, &order).await;
    assert_eq!(o["stripe_links"][0]["state"], "processing");
    assert_eq!(o["payments"], json!([]));
    let path = format!("{order}/stripe-link");
    let said = refused(&app, Method::POST, &path, Some(json!({}))).await;
    assert!(said.contains("on its way"), "{said}");
    let said = refused(&app, Method::DELETE, "/orders/stripe", None).await;
    assert!(said.contains("on its way"), "{said}");

    // In, but Stripe doesn't say its fee yet.
    let charge = |balance: Value| {
        json!({ "status": "succeeded", "latest_charge": {
            "amount": 3500, "created": 1_797_000_000, "balance_transaction": balance } })
    };
    {
        let mut f = fake.lock().unwrap();
        f.sessions[0]["payment_status"] = json!("paid");
        f.sessions[0]["payment_intent"] = charge(Value::Null);
    }
    let o = check(&app, &order).await;
    assert_eq!(o["balance"], 0.0);
    assert_eq!(o["payments"][0]["fee"], Value::Null);
    fake.lock().unwrap().sessions[0]["payment_intent"] =
        charge(json!({ "amount": 3500, "fee": 80 }));
    let o = check(&app, &order).await;
    assert_eq!(o["payments"][0]["fee"], 0.8);
}

#[tokio::test]
async fn a_payment_that_fails_leaves_the_order_unpaid() {
    let (fake, _, app, order) = shop().await;
    make(&app, &order).await;
    {
        let mut f = fake.lock().unwrap();
        f.pay(3500, "usd");
        f.sessions[0]["payment_status"] = json!("unpaid");
        f.sessions[0]["payment_intent"] =
            json!({ "status": "requires_payment_method", "latest_charge": null });
    }
    let o = check(&app, &order).await;
    let l = &o["stripe_links"][0];
    assert_eq!(l["state"], "closed");
    assert!(l["problem"].as_str().unwrap().contains("didn't go through"));
    assert_eq!(o["balance"], 35.0);
    assert_eq!(make(&app, &order).await["stripe_links"][1]["state"], "open");
}

#[tokio::test]
async fn a_quote_asks_for_its_deposit_first() {
    let (fake, _, app, _) = shop().await;
    let quote = json!({
        "items": [{ "description": "Lamp", "unit_price": 100 }],
        "deposit": { "pct": 50 },
    });
    let o = ok(&app, Method::POST, "/orders", Some(quote)).await;
    let order = format!("/orders/{}", o["id"].as_str().unwrap());
    let o = make(&app, &order).await;
    assert_eq!(o["stripe_links"][0]["asks"], "deposit");
    assert_eq!(o["stripe_links"][0]["amount"], 50.0);
    let name = "line_items[0][price_data][product_data][name]";
    assert_eq!(
        fake.lock().unwrap().links[0].2[name],
        format!("Deposit, quote #{}", o["number"])
    );
    // All of it in place of the deposit: one link is open at a time.
    let all = Some(json!({ "asks": "balance" }));
    let o = ok(&app, Method::POST, &format!("{order}/stripe-link"), all).await;
    assert_eq!(o["stripe_links"][0]["state"], "closed");
    assert_eq!(o["stripe_links"][1]["amount"], 100.0);
    assert!(!fake.lock().unwrap().links[0].1);
}

#[tokio::test]
async fn trouble_at_stripe_is_said_and_changes_nothing() {
    let (fake, pool, app, order) = shop().await;
    let path = format!("{order}/stripe-link");
    fake.lock().unwrap().denied = Some("payment_links");
    let said = refused(&app, Method::POST, &path, Some(json!({}))).await;
    assert!(
        said.contains("isn't allowed") && said.contains("rak_x"),
        "{said}"
    );
    fake.lock().unwrap().denied = None;
    make(&app, &order).await;

    fake.lock().unwrap().down = true;
    let pay = Some(json!({ "amount": 5 }));
    ok(&app, Method::POST, &format!("{order}/payments"), pay).await;
    rollcall::stripe::look(&pool, &Events::default())
        .await
        .unwrap();
    let s = ok(&app, Method::GET, "/orders/stripe", None).await;
    assert!(s["last_error"].as_str().unwrap().contains("500"), "{s}");
    assert_eq!(s["open_links"], 1);
    // The key stays while a link can't be closed, unless you say so.
    let said = refused(&app, Method::DELETE, "/orders/stripe", None).await;
    assert!(said.contains("couldn't be closed"), "{said}");
    ok(&app, Method::DELETE, "/orders/stripe?anyway=true", None).await;
    let o = ok(&app, Method::GET, &order, None).await;
    assert_eq!(o["stripe_links"][0]["state"], "closed");
}

#[tokio::test]
async fn a_key_of_another_account_waits_for_the_open_links() {
    let (_, _, app, order) = shop().await;
    make(&app, &order).await;
    let (_, other) = fake_stripe().await;
    let body = Some(json!({ "secret_key": other }));
    let said = refused(&app, Method::PUT, "/orders/stripe", body.clone()).await;
    assert!(said.contains("another Stripe account"), "{said}");
    ok(&app, Method::DELETE, "/orders/stripe", None).await;
    ok(&app, Method::PUT, "/orders/stripe", body).await;
}

#[tokio::test]
async fn a_payment_in_a_currency_the_order_left_is_pointed_out() {
    let (fake, pool, app, order) = shop().await;
    make(&app, &order).await;
    fake.lock().unwrap().pay(3500, "usd");
    pool.run(q("UPDATE orders SET currency = 'EUR'"))
        .await
        .unwrap();
    let o = check(&app, &order).await;
    assert_eq!(o["payments"], json!([]));
    let l = &o["stripe_links"][0];
    assert_eq!(l["state"], "paid");
    assert!(l["problem"].as_str().unwrap().contains("35.00 USD"), "{l}");
}

#[tokio::test]
async fn links_are_the_shops_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (fake, key) = fake_stripe().await;
    let body = Some(json!({ "secret_key": key }));
    ok(&bob, Method::PUT, "/orders/stripe", body).await;
    let order = json!({ "items": [{ "description": "Vase", "unit_price": 35 }] });
    let o = ok(&alice, Method::POST, "/orders", Some(order)).await;
    let path = format!("/orders/{}/stripe-link", o["id"].as_str().unwrap());
    let before = fake.lock().unwrap().asked;
    let (status, _) = call(&bob, Method::POST, &path, Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for (method, p) in [
        (Method::POST, format!("{path}/check")),
        (Method::DELETE, path.clone()),
    ] {
        assert_eq!(call(&bob, method, &p, None).await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(fake.lock().unwrap().asked, before);
    let said = refused(&alice, Method::POST, &path, Some(json!({}))).await;
    assert!(said.contains("Save your Stripe key first"), "{said}");
}
