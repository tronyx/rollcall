//! The link a customer opens their quote with: what it shows, what it keeps
//! to itself, and accepting it.

use super::*;
use rollcall::db::{Db, q};

/// "%PDF-1.4…" in base64.
const PDF: &str = "JVBERi0xLjQKJSVFT0YK";

struct Shop {
    pool: Db,
    /// The admin, whose shop isn't this one.
    admin: Router,
    alice: Router,
    alice_id: String,
    /// Nobody's sign-in: what a customer's browser has.
    anyone: Router,
    /// `/orders/{id}`.
    order: String,
}

async fn ok(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, v) = call(app, method, path, body).await;
    assert!(status.is_success(), "{path}: {status} {v}");
    v
}

async fn refused(app: &Router, method: Method, path: &str, body: Option<Value>) -> String {
    let (status, v) = call(app, method, path, body).await;
    assert!(status.is_client_error(), "{path}: {status} {v}");
    v.to_string()
}

/// Alice's shop with one quote, and links turned on.
async fn shop() -> Shop {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    let (alice, alice_id) = as_user_in(st.clone(), "alice").await;
    ok(
        &alice,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    switch(&admin, true).await;
    let c = ok(
        &alice,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Pat", "email": "pat@example.com", "notes": "slow payer" })),
    )
    .await;
    let o = ok(
        &alice,
        Method::POST,
        "/orders",
        Some(json!({
            "customer_id": c["id"], "status": "quote", "notes": "margin is thin",
            "postage": 7.77, "shipping": 5,
            "items": [{ "description": "Vase", "quantity": 2, "unit_price": 35,
                        "notes": "use old spool", "sku": "SECRET-SKU" }]
        })),
    )
    .await;
    Shop {
        pool,
        admin,
        alice,
        alice_id,
        anyone: rollcall::routes::api(st),
        order: format!("/orders/{}", o["id"].as_str().unwrap()),
    }
}

async fn switch(admin: &Router, on: bool) {
    let body = json!({ "customer_links": on });
    let s = ok(admin, Method::PUT, "/admin/settings", Some(body)).await;
    assert_eq!(s["customer_links"], on);
}

impl Shop {
    async fn get(&self) -> Value {
        ok(&self.alice, Method::GET, &self.order, None).await
    }

    fn link_path(&self) -> String {
        format!("{}/quote-link", self.order)
    }

    async fn ask(&self, app: &Router) -> (StatusCode, Value) {
        let version = &self.get().await["version"];
        let body = json!({ "version": version, "pdf": PDF });
        call(app, Method::POST, &self.link_path(), Some(body)).await
    }

    async fn link(&self) -> String {
        let (status, v) = self.ask(&self.alice).await;
        assert_eq!(status, StatusCode::CREATED, "{v}");
        assert_eq!(v["order"]["quote_link"]["state"], "open");
        v["token"].as_str().unwrap().to_string()
    }

    /// What's sent to a public path with this link.
    async fn open(&self, path: &str, token: &str) -> (StatusCode, Value) {
        let body = json!({ "token": token, "name": "Pat  Doe" });
        call(&self.anyone, Method::POST, path, Some(body)).await
    }

    async fn state_of(&self, token: &str) -> String {
        let (status, v) = self.open("/customer/quote", token).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        if v["state"] != "open" && v["state"] != "accepted" {
            // Nothing of the quote once it can't be accepted.
            assert_eq!(v["quote"], Value::Null, "{v}");
            assert_eq!(v["has_pdf"], false, "{v}");
            assert_eq!(self.pdf(token).await, StatusCode::NOT_FOUND);
            let (status, _) = self.open("/customer/quote/accept", token).await;
            assert_eq!(status, StatusCode::CONFLICT);
        }
        v["state"].as_str().unwrap().to_string()
    }

    async fn pdf(&self, token: &str) -> StatusCode {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/customer/quote/pdf")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "token": token }).to_string()))
            .unwrap();
        let resp = self.anyone.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        if status == StatusCode::OK {
            assert_eq!(resp.headers()["cache-control"], "no-store");
            assert_eq!(resp.headers()["content-type"], "application/pdf");
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            assert!(bytes.starts_with(b"%PDF-"));
        }
        status
    }

    /// Saves the order with these fields changed.
    async fn change(&self, fields: Value) {
        let o = self.get().await;
        let mut b = json!({
            "customer_id": o["customer_id"], "status": o["status"], "notes": o["notes"],
            "shipping": o["shipping"], "valid_until": o["valid_until"],
            "items": [{ "id": o["items"][0]["id"], "description": "Vase", "quantity": 2,
                        "unit_price": 35 }]
        });
        for (k, v) in fields.as_object().unwrap() {
            b[k] = v.clone();
        }
        ok(&self.alice, Method::PUT, &self.order, Some(b)).await;
    }
}

#[tokio::test]
async fn a_customer_sees_the_quote_and_accepts_it() {
    let s = shop().await;
    let token = s.link().await;
    let (status, v) = s.open("/customer/quote", &token).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "open");
    assert_eq!(v["quote"]["total"], 75.0);
    assert_eq!(v["quote"]["customer_name"], "Pat");
    assert_eq!(
        v["quote"]["items"],
        json!([{ "description": "Vase", "filament": null, "quantity": 2, "unit_price": 35.0 }])
    );
    // Nothing the shop keeps to itself.
    let text = v.to_string();
    for secret in [
        "margin",
        "slow payer",
        "old spool",
        "SECRET-SKU",
        "7.77",
        "example.com",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    for key in ["cost", "profit", "postage", "notes", "id"] {
        assert!(!text.contains(&format!("\"{key}\"")), "{key} in {text}");
    }
    assert_eq!(s.pdf(&token).await, StatusCode::OK);

    // Nobody accepts without a name.
    // Nor with one that hides, turns text around, or is a link or a ping
    // where the shop is told of it.
    for name in [
        "",
        "   ",
        "...",
        "\u{200b}",
        "a\u{7}b",
        "Pat\u{202e}eoD",
        "\u{2066}Pat",
        "<!channel>",
        "<https://evil.example|Open>",
        "[Open](https://evil.example)",
        "@everyone",
        &"x".repeat(101),
    ] {
        let body = json!({ "token": token, "name": name });
        let (status, v) = call(
            &s.anyone,
            Method::POST,
            "/customer/quote/accept",
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name:?} {v}");
    }
    let (status, v) = s.open("/customer/quote/accept", &token).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["state"], "accepted");
    assert_eq!(v["accepted_name"], "Pat Doe");
    // Again, under another name, changes nothing.
    let again = json!({ "token": token, "name": "Someone Else" });
    let v2 = ok(
        &s.anyone,
        Method::POST,
        "/customer/quote/accept",
        Some(again),
    )
    .await;
    assert_eq!(v2, v);

    // The order stays a quote, for the shop to confirm.
    let o = s.get().await;
    assert_eq!(o["status"], "quote");
    let l = &o["quote_link"];
    assert_eq!(l["state"], "accepted");
    assert_eq!(l["accepted_name"], "Pat Doe");
    assert_eq!(l["changed"], false);
    assert_eq!(o["quote_accepted_at"], l["accepted_at"]);
    assert!(l["document_id"].is_string());
    let list = ok(&s.alice, Method::GET, "/orders", None).await;
    assert!(list.to_string().contains("quote_accepted_at\":\""));
    let h = ok(&s.alice, Method::GET, &format!("{}/history", s.order), None).await;
    assert_eq!(h[0]["entity"], "quote_link");
    assert_eq!(h[0]["action"], "accepted");
    assert_eq!(h[0]["via"], "The customer");
    assert_eq!(h[0]["changes"]["name"][1], "Pat Doe");
    assert!(!h.to_string().contains(&token));

    let docs = ok(
        &s.alice,
        Method::GET,
        &format!("{}/documents", s.order),
        None,
    )
    .await;
    assert_eq!(docs[0]["for_link"], true);

    // Changed and confirmed after: the customer still sees what they
    // accepted, and the shop that it changed.
    s.change(json!({ "shipping": 9, "status": "confirmed" }))
        .await;
    assert_eq!(s.state_of(&token).await, "accepted");
    let (_, v) = s.open("/customer/quote", &token).await;
    assert_eq!(v["quote"]["total"], 75.0);
    assert_eq!(s.get().await["quote_link"]["changed"], true);

    // It ends 30 days on.
    s.pool
        .run(
            q("UPDATE quote_links SET accepted_at = $1, expires_at = $1")
                .bind(rollcall::db::now() - chrono::Duration::days(31)),
        )
        .await
        .unwrap();
    let (_, v) = s.open("/customer/quote", &token).await;
    assert_eq!(
        (&v["state"], &v["quote"]),
        (&json!("expired"), &Value::Null)
    );
    assert_eq!(v["accepted_name"], Value::Null);
    assert_eq!(s.get().await["quote_link"]["state"], "accepted");
}

#[tokio::test]
async fn a_link_ends_when_the_quote_does() {
    let s = shop().await;
    let token = s.link().await;
    assert_eq!(s.state_of(&token).await, "open");
    // The shop's own notes aren't what the customer was sent.
    s.change(json!({ "notes": "call first" })).await;
    let invoice = json!({ "business_name": "Alice Prints", "note": "New terms" });
    ok(&s.alice, Method::PUT, "/orders/invoice", Some(invoice)).await;
    assert_eq!(s.state_of(&token).await, "open");
    // The price is, and so is a note on the order.
    s.change(json!({ "shipping": 6 })).await;
    assert_eq!(s.state_of(&token).await, "changed");
    assert_eq!(s.get().await["quote_link"]["state"], "changed");
    s.change(json!({ "shipping": 5, "invoice_note": "Half now" }))
        .await;
    assert_eq!(s.state_of(&token).await, "changed");
    // Put back, it's what was sent again.
    s.change(json!({ "shipping": 5 })).await;
    assert_eq!(s.state_of(&token).await, "open");

    s.pool
        .run(
            q("UPDATE quote_links SET expires_at = $1")
                .bind(rollcall::db::now() - chrono::Duration::seconds(1)),
        )
        .await
        .unwrap();
    assert_eq!(s.state_of(&token).await, "expired");

    // A new one carries the shop's usual note, and stops the last.
    let new = s.link().await;
    let (status, _) = s.open("/customer/quote", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, v) = s.open("/customer/quote", &new).await;
    assert_eq!(v["quote"]["note"], "New terms");
    assert_eq!(v["business_name"], "Alice Prints");
    s.change(json!({ "status": "confirmed" })).await;
    assert_eq!(s.state_of(&new).await, "closed");
}

#[tokio::test]
async fn names_from_everywhere_are_taken() {
    let s = shop().await;
    for name in [
        "Zoë O’Brien-Smith, Jr. (Acme)",
        "山田太郎",
        "علی\u{200c}رضا",
        "Pat & Lee",
    ] {
        let token = s.link().await;
        let body = json!({ "token": token, "name": name });
        let v = ok(
            &s.anyone,
            Method::POST,
            "/customer/quote/accept",
            Some(body),
        )
        .await;
        assert_eq!(v["accepted_name"], name);
    }
}

#[tokio::test]
async fn where_it_goes_is_part_of_the_quote() {
    let s = shop().await;
    let cid = s.get().await["customer_id"].clone();
    let address = |line: &str| json!({ "label": "Home", "line1": line, "city": "Springfield" });
    let path = format!("/customers/{}/addresses", cid.as_str().unwrap());
    let a = ok(&s.alice, Method::POST, &path, Some(address("1 Main St"))).await;
    // The answer is the customer, or the address itself.
    let id = match a["addresses"].as_array() {
        Some(all) => all.last().unwrap()["id"].clone(),
        None => a["id"].clone(),
    };
    let token = s.link().await;
    s.change(json!({ "address_id": id })).await;
    assert_eq!(s.state_of(&token).await, "changed");

    // The shop's name and details stay as they were on the PDF.
    let name = |n: &str| Some(json!({ "business_name": n, "business_details": n }));
    ok(&s.alice, Method::PUT, "/orders/invoice", name("Before")).await;
    let token = s.link().await;
    ok(&s.alice, Method::PUT, "/orders/invoice", name("After")).await;
    let (_, v) = s.open("/customer/quote", &token).await;
    assert_eq!(v["business_name"], "Before");
    assert_eq!(v["business_details"], "Before");
    // Not told to the customer with the quote: it's on the PDF.
    assert!(!v.to_string().contains("Main St"), "{v}");
}

/// One made before links kept the address and the shop's name.
#[tokio::test]
async fn an_older_link_asks_for_a_new_one() {
    let s = shop().await;
    let token = s.link().await;
    let shown: String = s
        .pool
        .scalar(q("SELECT shown FROM quote_links"))
        .await
        .unwrap();
    let mut shown: Value = serde_json::from_str(&shown).unwrap();
    for key in ["rest", "business_name", "business_details"] {
        assert!(shown.as_object_mut().unwrap().remove(key).is_some());
    }
    s.pool
        .run(q("UPDATE quote_links SET shown = $1").bind(shown.to_string()))
        .await
        .unwrap();
    assert_eq!(s.state_of(&token).await, "changed");
}

#[tokio::test]
async fn an_erased_customer_leaves_no_link() {
    let s = shop().await;
    let token = s.link().await;
    s.open("/customer/quote/accept", &token).await;
    let cid = s.get().await["customer_id"].clone();
    let erase = format!("/customers/{}/erase", cid.as_str().unwrap());
    ok(&s.alice, Method::POST, &erase, None).await;
    let (status, _) = s.open("/customer/quote", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let left: i64 = s
        .pool
        .scalar(q("SELECT count(*) FROM quote_links"))
        .await
        .unwrap();
    assert_eq!(left, 0);
    let history = format!("{}/history", s.order);
    let h = ok(&s.alice, Method::GET, &history, None).await;
    assert!(h.to_string().contains("accepted"), "{h}");
    assert!(!h.to_string().contains("Pat"), "{h}");
}

#[tokio::test]
async fn a_link_lasts_as_long_as_the_quote() {
    let s = shop().await;
    let now = rollcall::db::now();
    let day = |n| (now + chrono::Duration::days(n)).date_naive().to_string();
    s.change(json!({ "valid_until": day(60) })).await;
    s.link().await;
    let at = s.get().await["quote_link"]["expires_at"].clone();
    let noon = format!("{}T12:00", day(61));
    assert!(at.as_str().unwrap().starts_with(&noon), "{at}");
    // A year at most.
    s.change(json!({ "valid_until": "2099-05-01" })).await;
    s.link().await;
    let at = s.get().await["quote_link"]["expires_at"].clone();
    assert!(at.as_str().unwrap().starts_with(&day(365)), "{at}");
    s.change(json!({ "valid_until": "2020-05-01" })).await;
    let (status, v) = s.ask(&s.alice).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(v.to_string().contains("last day has passed"), "{v}");
}

#[tokio::test]
async fn a_cancelled_link_opens_nothing() {
    let s = shop().await;
    let token = s.link().await;
    let o = ok(&s.alice, Method::DELETE, &s.link_path(), None).await;
    assert_eq!(o["quote_link"], Value::Null);
    for path in ["/customer/quote", "/customer/quote/accept"] {
        assert_eq!(s.open(path, &token).await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(s.pdf(&token).await, StatusCode::NOT_FOUND);

    // An accepted one can be ended too, and what was accepted stays.
    let token = s.link().await;
    s.open("/customer/quote/accept", &token).await;
    let o = ok(&s.alice, Method::DELETE, &s.link_path(), None).await;
    assert_eq!(o["quote_link"]["state"], "accepted");
    assert!(o["quote_accepted_at"].is_string());
    // A new one asks again, so the quote no longer counts as accepted.
    s.link().await;
    assert_eq!(s.get().await["quote_accepted_at"], Value::Null);
    ok(&s.alice, Method::DELETE, &s.link_path(), None).await;
    assert!(s.get().await["quote_accepted_at"].is_string());
    let (status, _) = s.open("/customer/quote", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn links_are_off_until_an_admin_turns_them_on() {
    let s = shop().await;
    let token = s.link().await;
    switch(&s.admin, false).await;
    for path in ["/customer/quote", "/customer/quote/accept"] {
        assert_eq!(s.open(path, &token).await.0, StatusCode::NOT_FOUND);
    }
    let (status, v) = s.ask(&s.alice).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{v}");
    let on = ok(&s.alice, Method::GET, "/orders/quote-links", None).await;
    assert_eq!(on["enabled"], false);
    let body = Some(json!({ "customer_links": true }));
    let (status, _) = call(&s.alice, Method::PUT, "/admin/settings", body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Off on a new server.
    let fresh = app(test_db().await).await;
    let settings = ok(&fresh, Method::GET, "/admin/settings", None).await;
    assert_eq!(settings["customer_links"], false);

    // A shop that's turned off has none either.
    switch(&s.admin, true).await;
    assert_eq!(s.state_of(&token).await, "open");
    let off = Some(json!({ "enabled": false }));
    ok(&s.alice, Method::PUT, "/orders/settings", off).await;
    let (status, _) = s.open("/customer/quote", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_the_shop_makes_links_and_only_for_an_open_quote() {
    let s = shop().await;
    let (bob, _) = as_user(&s.pool, "bob").await;
    let (vic, _) = as_user(&s.pool, "vic").await;
    let invite = Some(json!({ "username": "vic", "role": "viewer" }));
    ok(&s.alice, Method::POST, "/orders/invites", invite).await;
    let accept = format!("/orders/shop/invites/{}/accept", s.alice_id);
    ok(&vic, Method::POST, &accept, None).await;
    for (who, want) in [
        (&bob, StatusCode::NOT_FOUND),
        (&vic, StatusCode::FORBIDDEN),
        (&s.anyone, StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(s.ask(who).await.0, want);
        assert_eq!(
            call(who, Method::DELETE, &s.link_path(), None).await.0,
            want
        );
    }

    // From the order as it was, or with something that's no PDF: no.
    let version = s.get().await["version"].as_i64().unwrap();
    for body in [
        json!({ "version": version - 1, "pdf": PDF }),
        json!({ "version": version, "pdf": "PGh0bWw+" }),
    ] {
        refused(&s.alice, Method::POST, &s.link_path(), Some(body)).await;
    }
    assert_eq!(s.get().await["quote_link"], Value::Null);
    let documents = format!("{}/documents", s.order);
    let kept = ok(&s.alice, Method::GET, &documents, None).await;
    assert_eq!(kept, json!([]));

    s.change(json!({ "status": "confirmed" })).await;
    let (status, v) = s.ask(&s.alice).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(v.to_string().contains("Only an open quote"), "{v}");
}

#[tokio::test]
async fn made_up_links_get_one_answer_and_then_a_wait() {
    let s = shop().await;
    let (_, unknown) = s.open("/customer/quote", &"a".repeat(64)).await;
    for token in ["", "nope", &"é".repeat(32), &"a".repeat(3000)] {
        let (status, v) = s.open("/customer/quote", token).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(v, unknown);
    }
    let (status, _) = s.open("/customer/quote", &"a".repeat(8000)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    // Looking and accepting count together.
    for _ in 0..54 {
        let (status, _) = s.open("/customer/quote/accept", "nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, _) = s.open("/customer/quote", "nope").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn two_at_once_accept_it_once() {
    let s = shop().await;
    let token = s.link().await;
    let (a, b) = tokio::join!(
        s.open("/customer/quote/accept", &token),
        s.open("/customer/quote/accept", &token)
    );
    assert!(
        a.0 == StatusCode::OK || b.0 == StatusCode::OK,
        "{a:?} {b:?}"
    );
    let n: i64 = s
        .pool
        .scalar(q(
            "SELECT count(*) FROM shop_history WHERE action = 'accepted'",
        ))
        .await
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(s.state_of(&token).await, "accepted");
}

#[tokio::test]
async fn the_shop_is_told_of_an_accepted_quote() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let admin = signed_in(st.clone()).await;
    switch(&admin, true).await;
    let on = Some(json!({ "enabled": true }));
    ok(&admin, Method::PUT, "/orders/settings", on).await;
    let (url, got) = webhook_receiver().await;
    let hook = json!({
        "kind": "webhook", "name": "Hook", "url": url, "on_low_stock": false,
        "on_print_pending": false, "on_drying_due": false, "events": ["quote_accepted"]
    });
    ok(&admin, Method::POST, "/notifications/channels", Some(hook)).await;
    let order = json!({ "status": "quote", "currency": "USD",
                        "items": [{ "description": "Vase", "unit_price": 35 }] });
    let o = ok(&admin, Method::POST, "/orders", Some(order)).await;
    let me = st.pool.scalar(q("SELECT id FROM users")).await.unwrap();
    st.notify.scan(me).await.unwrap();
    let path = format!("/orders/{}/quote-link", o["id"].as_str().unwrap());
    let body = json!({ "version": o["version"], "pdf": PDF });
    let made = ok(&admin, Method::POST, &path, Some(body)).await;
    st.notify.scan(me).await.unwrap();
    assert!(got.lock().unwrap().is_empty());

    let mut events = st.events.subscribe();
    let accept = json!({ "token": made["token"], "name": "Pat Doe" });
    let anyone = rollcall::routes::api(st.clone());
    ok(
        &anyone,
        Method::POST,
        "/customer/quote/accept",
        Some(accept),
    )
    .await;
    assert_eq!(events.try_recv().unwrap().topic, "orders");
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    let told = got.lock().unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    let v = &told[0].1;
    assert_eq!(v["event"], "quote_accepted");
    assert_eq!(v["title"], "A quote was accepted");
    assert!(v.to_string().contains("35.00 USD, by Pat Doe"), "{v}");
}

#[tokio::test]
async fn a_restore_keeps_what_was_accepted_but_opens_no_link() {
    let s = shop().await;
    let token = s.link().await;
    s.open("/customer/quote/accept", &token).await;
    let other = json!({ "status": "quote", "items": [{ "description": "Bowl", "unit_price": 9 }] });
    let o = ok(&s.alice, Method::POST, "/orders", Some(other)).await;
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let body = json!({ "version": o["version"], "pdf": PDF });
    let made = ok(
        &s.alice,
        Method::POST,
        &format!("{path}/quote-link"),
        Some(body),
    )
    .await;
    let file = ok(&s.admin, Method::POST, "/admin/backups", None).await;
    let restore = format!("/admin/backups/{}/restore", file["name"].as_str().unwrap());
    ok(&s.admin, Method::POST, &restore, None).await;
    for t in [&token, made["token"].as_str().unwrap()] {
        let (status, _) = s.open("/customer/quote", t).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    assert_eq!(s.get().await["quote_link"]["accepted_name"], "Pat Doe");
    let o = ok(&s.alice, Method::GET, &path, None).await;
    assert_eq!(o["quote_link"], Value::Null);
}
