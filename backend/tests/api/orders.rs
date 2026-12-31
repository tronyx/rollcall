//! Orders and customers: items, totals, status history, prints counted
//! toward items, and keeping each account's to itself.

use super::*;

#[tokio::test]
async fn orders_are_off_until_turned_on() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, s) = call(&app, Method::GET, "/orders/settings", None).await;
    assert_eq!(s, json!({ "enabled": false }));
    let (status, s) = call(
        &app,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s, json!({ "enabled": true }));
    let (_, s) = call(&app, Method::GET, "/orders/settings", None).await;
    assert_eq!(s["enabled"], true);
}

#[tokio::test]
async fn an_order_from_quote_to_completed() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;

    let (status, customer) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "  Dana Smith ", "email": "dana@example.com", "phone": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{customer}");
    assert_eq!(customer["name"], "Dana Smith");
    assert_eq!(customer["phone"], Value::Null);
    let customer_id = customer["id"].as_str().unwrap().to_string();

    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();

    let (status, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "customer_id": customer_id,
            "source": "Etsy",
            "external_ref": "3412",
            "discount": 2,
            "shipping": 5.5,
            "tax": 1.25,
            "items": [
                { "description": "Dragon", "quantity": 2, "unit_price": 12.5,
                  "filament_id": filament_id },
                { "description": "Keychain", "quantity": 3, "unit_price": 3 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["number"], 1);
    assert_eq!(order["status"], "quote");
    // Ordered today unless it says.
    let made = order["created_at"].as_str().unwrap().to_string();
    assert_eq!(order["ordered_on"], made[..10]);
    assert_eq!(order["currency"], "USD");
    assert_eq!(order["customer_name"], "Dana Smith");
    assert_eq!(order["subtotal"], 34.0);
    assert_eq!(order["total"], 38.75);
    assert_eq!(order["pieces"], 5);
    assert_eq!(order["printed"], 0);
    assert_eq!(order["cost"], Value::Null);
    assert_eq!(order["items"][0]["filament_name"], "Bambu Lab PETG Red");
    assert_eq!(order["events"][0]["status"], "quote");
    let id = order["id"].as_str().unwrap().to_string();
    let dragon = order["items"][0]["id"].as_str().unwrap().to_string();

    // A second order gets the next number.
    let (_, second) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(second["number"], 2);
    assert_eq!(second["customer_id"], Value::Null);

    // Moving it on keeps a history, with notes.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed", "note": "Paid on Etsy" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["status"], "confirmed");
    assert_eq!(moved["events"][1]["note"], "Paid on Etsy");

    // A print made for the dragon counts toward it, and its cost toward the order.
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Dragon x2", "filaments": [{ "spool_id": spool_id, "grams": 100 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let print_id = print["id"].as_str().unwrap().to_string();
    let (status, linked) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/items/{dragon}/prints"),
        Some(json!({ "print_id": print_id, "pieces": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!(linked["items"][0]["printed"], 2);
    assert_eq!(linked["printed"], 2);
    assert_eq!(linked["grams"], 100.0);
    let cost = linked["cost"].as_f64().unwrap();
    assert!(cost > 0.0, "{linked}");
    let profit = linked["profit"].as_f64().unwrap();
    assert!((profit - (32.0 - cost)).abs() < 0.001, "{linked}");

    // Two of the three keychains are marked printed by hand.
    let keychain = order["items"][1]["id"].as_str().unwrap().to_string();
    let (status, marked) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}/items/{keychain}/printed"),
        Some(json!({ "pieces": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    assert_eq!(marked["items"][1]["printed"], 2);
    assert_eq!(marked["items"][1]["printed_by_hand"], 2);
    assert_eq!(marked["printed"], 4);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}/items/{keychain}/printed"),
        Some(json!({ "pieces": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, marked) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}/items/{keychain}/printed"),
        Some(json!({ "pieces": 0 })),
    )
    .await;
    assert_eq!(marked["printed"], 2);
    assert_eq!(marked["items"][1]["printed_by_hand"], 0);

    // Changing the order keeps the items sent with their ids (and their
    // prints), adds new ones and drops the rest.
    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({
            "customer_id": customer_id,
            "source": "Etsy",
            "external_ref": "3412",
            "status": "ready",
            "paid": true,
            "items": [
                { "id": dragon, "description": "Dragon (red)", "quantity": 2, "unit_price": 13 },
                { "description": "Stand", "unit_price": 4 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let items = changed["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], dragon.as_str());
    assert_eq!(items[0]["printed"], 2);
    assert_eq!(items[1]["description"], "Stand");
    assert_eq!(items[1]["quantity"], 1);
    assert_eq!(changed["subtotal"], 30.0);
    assert!(changed["paid_at"].is_string());
    assert_eq!(changed["events"].as_array().unwrap().len(), 3);

    // Being put together from its printed parts: a status of its own, kept
    // in the history, and found by the status filter.
    let (status, assembling) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "assembling" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assembling}");
    assert_eq!(assembling["status"], "assembling");
    assert_eq!(assembling["events"].as_array().unwrap().len(), 4);
    let (_, l) = call(&app, Method::GET, "/orders?status=assembling", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1);

    // Waiting for the customer to pick it up: a status of its own, kept in
    // the history, without a shipped date.
    let (status, waiting) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "pickup" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{waiting}");
    assert_eq!(waiting["status"], "pickup");
    assert!(waiting["shipped_at"].is_null());
    assert_eq!(waiting["events"].as_array().unwrap().len(), 5);
    let (_, l) = call(&app, Method::GET, "/orders?status=pickup", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1);

    // Shipped notes when; the customer's total counts it.
    let (_, shipped) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "shipped" })),
    )
    .await;
    assert!(shipped["shipped_at"].is_string());
    let (_, c) = call(
        &app,
        Method::GET,
        &format!("/customers/{customer_id}"),
        None,
    )
    .await;
    assert_eq!(c["order_count"], 1);
    assert_eq!(c["spent"]["USD"], 30.0);

    // Filters: by status, by customer, by words.
    let count = |v: &Value| v.as_array().unwrap().len();
    let (_, l) = call(&app, Method::GET, "/orders?status=shipped,completed", None).await;
    assert_eq!(count(&l), 1);
    let (_, l) = call(&app, Method::GET, "/orders?status=quote", None).await;
    assert_eq!(l[0]["number"], 2);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/orders?customer_id={customer_id}"),
        None,
    )
    .await;
    assert_eq!(count(&l), 1);
    let (_, l) = call(&app, Method::GET, "/orders?q=vase", None).await;
    assert_eq!(l[0]["number"], 2);
    let (_, l) = call(&app, Method::GET, "/orders?q=%232", None).await;
    assert_eq!(count(&l), 1);
    assert_eq!(l[0]["number"], 2);
    let (_, l) = call(&app, Method::GET, "/orders?q=etsy%20dragon", None).await;
    assert_eq!(l[0]["number"], 1);
    let (_, l) = call(&app, Method::GET, "/orders?q=3412", None).await;
    assert_eq!(l[0]["number"], 1);
    let (status, _) = call(&app, Method::GET, "/orders?status=lost", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The print names the order it counts toward, even once the order is done.
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(p["orders"].as_array().unwrap().len(), 1, "{p}");
    assert_eq!(p["orders"][0]["order_id"], id.as_str());
    assert_eq!(p["orders"][0]["item_id"], dragon.as_str());
    assert_eq!(p["orders"][0]["number"], 1);
    assert_eq!(p["orders"][0]["status"], o["status"]);
    assert!(
        ["shipped", "completed"].contains(&o["status"].as_str().unwrap()),
        "{o}"
    );
    let (_, l) = call(&app, Method::GET, "/prints", None).await;
    let listed = l
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == print_id.as_str())
        .unwrap();
    assert_eq!(listed["orders"][0]["order_id"], id.as_str());

    // Unlinking the print takes it off; deleting the customer keeps the order.
    let (_, unlinked) = call(
        &app,
        Method::DELETE,
        &format!("/orders/{id}/items/{dragon}/prints/{print_id}"),
        None,
    )
    .await;
    assert_eq!(unlinked["printed"], 0);
    assert_eq!(unlinked["cost"], Value::Null);
    let (_, p) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(p["orders"], json!([]), "{p}");

    // The print is still there.
    let (status, _) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn orders_are_checked() {
    let pool = test_db().await;
    let app = app(pool).await;
    let bad = [
        json!({ "items": [{ "description": " " }] }),
        json!({ "items": [{ "description": "A", "quantity": 0 }] }),
        json!({ "items": [{ "description": "A", "unit_price": -1 }] }),
        json!({ "discount": -5 }),
        json!({ "discount": 10.01, "items": [{ "description": "A", "quantity": 2, "unit_price": 5 }] }),
        json!({ "discount": 13.01, "shipping": 2, "tax": 1,
                "items": [{ "description": "A", "quantity": 2, "unit_price": 5 }] }),
        json!({ "currency": "dollars" }),
        json!({ "customer_id": "01890000-0000-7000-8000-000000000000" }),
    ];
    for body in bad {
        let (status, r) = call(&app, Method::POST, "/orders", Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {r}");
    }
    // A discount of the whole subtotal is fine.
    let (status, r) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "discount": 10, "items": [{ "description": "A", "quantity": 2, "unit_price": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    // So is one of the whole total, shipping and tax included: a free order.
    let (status, r) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "discount": 13, "shipping": 2, "tax": 1,
                     "items": [{ "description": "A", "quantity": 2, "unit_price": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r["total"], 0.0);
    let (status, _) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "currency": "eur", "items": [] })),
    )
    .await;
    assert_eq!(o["currency"], "EUR");
    assert_eq!(o["total"], 0.0);
}

/// How an order reaches its customer: shipped unless chosen, kept when an
/// update leaves it out, and dropped off through Pending delivery.
#[tokio::test]
async fn orders_ship_pick_up_or_are_delivered() {
    let pool = test_db().await;
    let app = app(pool).await;
    let item = json!([{ "description": "Vase", "quantity": 1, "unit_price": 20 }]);

    let (status, shipped) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": item })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{shipped}");
    assert_eq!(shipped["delivery_method"], "ship");

    let (status, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "delivery_method": "delivery", "items": item })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["delivery_method"], "delivery");
    let id = order["id"].as_str().unwrap().to_string();

    // Saved without one, as an older client would: it keeps its own.
    let (status, kept) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "due_date": "2026-12-30", "items": item })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["delivery_method"], "delivery");
    assert_eq!(kept["due_date"], "2026-12-30");

    let (status, r) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "delivery_method": "drone", "items": item })),
    )
    .await;
    assert!(status.is_client_error(), "{status}: {r}");

    // Waiting to be dropped off: a status of its own, in the history.
    let (status, waiting) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "delivery" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{waiting}");
    assert_eq!(waiting["status"], "delivery");
    assert!(waiting["shipped_at"].is_null());
    assert_eq!(waiting["events"].as_array().unwrap().len(), 2);
    let (_, l) = call(&app, Method::GET, "/orders?status=delivery", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1);

    let (status, picked) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "delivery_method": "pickup", "items": item })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{picked}");
    assert_eq!(picked["delivery_method"], "pickup");
    assert_eq!(picked["status"], "delivery");
}

#[tokio::test]
async fn each_account_sees_only_its_own_orders() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, c) = call(
        &alice,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Dana" })),
    )
    .await;
    let customer = c["id"].as_str().unwrap().to_string();
    let (_, o) = call(
        &alice,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": customer, "items": [{ "description": "Dragon" }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let item = o["items"][0]["id"].as_str().unwrap().to_string();

    let (_, list) = call(&bob, Method::GET, "/orders", None).await;
    assert_eq!(list, json!([]));
    let (_, list) = call(&bob, Method::GET, "/customers", None).await;
    assert_eq!(list, json!([]));
    for (method, path) in [
        (Method::GET, format!("/orders/{id}")),
        (Method::POST, format!("/orders/{id}/archive")),
        (Method::GET, format!("/customers/{customer}")),
        (Method::DELETE, format!("/customers/{customer}")),
    ] {
        let (status, _) = call(&bob, method.clone(), &path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/orders/{id}/items/{item}/printed"),
        Some(json!({ "pieces": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Bob can't use Alice's customer, or count his print toward her order.
    let (status, _) = call(
        &bob,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": customer })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut body = new_spool("Blue", "#0000FF", 800.0);
    body["status"] = json!("active");
    let (_, spool) = call(&bob, Method::POST, "/spools", Some(body)).await;
    let (_, print) = call(
        &bob,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Bob's", "filaments": [{ "spool_id": spool["id"], "grams": 5 }] })),
    )
    .await;
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/orders/{id}/items/{item}/prints"),
        Some(json!({ "print_id": print["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &alice,
        Method::POST,
        &format!("/orders/{id}/items/{item}/prints"),
        Some(json!({ "print_id": print["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn customers_have_named_addresses() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (_, dana) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Dana" })),
    )
    .await;
    let dana_id = dana["id"].as_str().unwrap().to_string();
    assert_eq!(dana["addresses"], json!([]));

    let (status, dana) = call(
        &app,
        Method::POST,
        &format!("/customers/{dana_id}/addresses"),
        Some(json!({
            "label": " Home ", "line1": "12 Maple Street", "line2": "",
            "city": "Springfield", "region": "IL", "postal_code": "62704", "country": "US"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dana}");
    assert_eq!(dana["addresses"][0]["label"], "Home");
    assert_eq!(dana["addresses"][0]["line2"], Value::Null);
    let (_, dana) = call(
        &app,
        Method::POST,
        &format!("/customers/{dana_id}/addresses"),
        Some(json!({ "label": "Work", "recipient": "Dana at Acme", "line1": "1 Office Park" })),
    )
    .await;
    let home = dana["addresses"][0]["id"].as_str().unwrap().to_string();
    let work = dana["addresses"][1]["id"].as_str().unwrap().to_string();

    // Both a name and a street are needed.
    for bad in [
        json!({ "label": "", "line1": "1 Road" }),
        json!({ "label": "Cabin", "line1": " " }),
    ] {
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/customers/{dana_id}/addresses"),
            Some(bad),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let (_, dana) = call(
        &app,
        Method::PUT,
        &format!("/customers/{dana_id}/addresses/{work}"),
        Some(json!({ "label": "Work", "line1": "2 Office Park", "city": "Shelbyville" })),
    )
    .await;
    assert_eq!(dana["addresses"][1]["line1"], "2 Office Park");
    assert_eq!(dana["addresses"][1]["recipient"], Value::Null);

    // An order ships to one of its customer's addresses.
    let (status, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": dana_id, "address_id": work,
                     "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["address"]["label"], "Work");
    assert_eq!(order["address"]["city"], "Shelbyville");
    let id = order["id"].as_str().unwrap().to_string();

    // Not another customer's, and not without a customer.
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Sam" })),
    )
    .await;
    for body in [
        json!({ "customer_id": sam["id"], "address_id": home, "items": [] }),
        json!({ "address_id": home, "items": [] }),
    ] {
        let (status, _) = call(&app, Method::POST, "/orders", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let sam_id = sam["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/customers/{sam_id}/addresses/{home}"),
        Some(json!({ "label": "Home", "line1": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting the address leaves the order without one.
    let (status, dana) = call(
        &app,
        Method::DELETE,
        &format!("/customers/{dana_id}/addresses/{work}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dana["addresses"].as_array().unwrap().len(), 1);
    // An order ships there, so the address is archived, not deleted: the
    // order keeps it, and Dana's list no longer offers it.
    let (_, order) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(order["address_id"], work.as_str());
    assert_eq!(order["address"]["label"], "Work");
    assert_eq!(order["customer_id"], dana_id.as_str());

    // Another account can't see or add to Dana's addresses.
    let (bob, _) = as_user(&pool, "bob").await;
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/customers/{dana_id}/addresses"),
        Some(json!({ "label": "Home", "line1": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A customer with no orders is deleted, with their addresses.
    let (_, kim) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Kim" })),
    )
    .await;
    let kim_id = kim["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::POST,
        &format!("/customers/{kim_id}/addresses"),
        Some(json!({ "label": "Home", "line1": "3 Elm" })),
    )
    .await;
    let (status, _) = call(&app, Method::DELETE, &format!("/customers/{kim_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let left: i64 = pool
        .scalar(
            rollcall::db::q("SELECT count(*) FROM customer_addresses WHERE customer_id = $1")
                .bind(uuid::Uuid::parse_str(&kim_id).unwrap()),
        )
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// A customer with orders is archived, never deleted, so their orders keep
/// them: archived, they're hidden from the lists until unarchived.
#[tokio::test]
async fn a_customer_with_orders_is_archived_not_deleted() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, dana) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Dana" })),
    )
    .await;
    let dana_id = dana["id"].as_str().unwrap().to_string();
    assert_eq!(dana["archived_at"], Value::Null);
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": dana_id, "items": [{ "description": "Vase" }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();

    let (status, body) = call(&app, Method::DELETE, &format!("/customers/{dana_id}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, dana) = call(
        &app,
        Method::POST,
        &format!("/customers/{dana_id}/archive"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dana}");
    assert_ne!(dana["archived_at"], Value::Null);
    let (_, list) = call(&app, Method::GET, "/customers", None).await;
    assert_ne!(list[0]["archived_at"], Value::Null);
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["customer_id"], dana_id.as_str());
    assert_eq!(o["customer_name"], "Dana");

    let (status, dana) = call(
        &app,
        Method::POST,
        &format!("/customers/{dana_id}/unarchive"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dana["archived_at"], Value::Null);
}

#[tokio::test]
async fn payments_leave_a_balance() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;

    // The ways to pay, with a card surcharge.
    let (status, card) = call(
        &app,
        Method::POST,
        "/payment-methods",
        Some(json!({ "name": "Card", "surcharge_pct": 3, "surcharge_flat": 0.3 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{card}");
    assert_eq!(card["on_invoices"], true);
    assert_eq!(card["recommended"], false);
    let card_id = card["id"].as_str().unwrap().to_string();
    let (_, venmo) = call(
        &app,
        Method::POST,
        "/payment-methods",
        Some(json!({ "name": "Venmo", "details": "@maker", "recommended": true })),
    )
    .await;
    let (_, methods) = call(&app, Method::GET, "/payment-methods", None).await;
    assert_eq!(methods[0]["name"], "Card");
    assert_eq!(methods[1]["details"], "@maker");
    let (status, _) = call(
        &app,
        Method::POST,
        "/payment-methods",
        Some(json!({ "name": "Gold", "surcharge_pct": 120 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/payment-methods/{card_id}"),
        Some(json!({ "name": "Card", "surcharge_pct": 2.5, "on_invoices": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["on_invoices"], false);
    // Where to pay online: an https address, kept until it's emptied.
    let path = format!("/payment-methods/{}", venmo["id"].as_str().unwrap());
    let link = "https://paypal.me/maker/{amount}{currency}";
    let named = |link: Value| json!({ "name": "PayPal", "link": link });
    let (status, linked) = call(&app, Method::PUT, &path, Some(named(json!(link)))).await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!(linked["link"], link);
    for bad in [
        "http://paypal.me/maker",
        "javascript:alert(1)",
        "paypal.me/maker",
        "https:a",
        "https://paypal.me/maker/{name}",
        "https://{currency}.example.com/pay",
        "https://user:pw@example.com/pay",
        "https://paypal.me/the maker",
    ] {
        let (status, _) = call(&app, Method::PUT, &path, Some(named(json!(bad)))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (_, kept) = call(&app, Method::PUT, &path, Some(json!({ "name": "PayPal" }))).await;
    assert_eq!(kept["link"], link);
    let (_, emptied) = call(&app, Method::PUT, &path, Some(named(json!("")))).await;
    assert_eq!(emptied["link"], Value::Null);
    let (_, theirs) = call(&bob, Method::GET, "/payment-methods", None).await;
    assert_eq!(theirs, json!([]));
    let (status, _) = call(
        &bob,
        Method::DELETE,
        &format!("/payment-methods/{card_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Two items paid for, then a third added a week later.
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [
            { "description": "Dragon", "unit_price": 20 },
            { "description": "Stand", "unit_price": 5 }
        ] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    assert_eq!(o["balance"], 25.0);
    assert_eq!(o["payments"], json!([]));
    let (status, paid) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 25, "method": "Venmo", "paid_on": "2026-12-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{paid}");
    assert_eq!(paid["amount_paid"], 25.0);
    assert_eq!(paid["balance"], 0.0);
    assert!(paid["paid_at"].is_string());
    assert_eq!(paid["payments"][0]["method"], "Venmo");
    assert_eq!(paid["payments"][0]["paid_on"], "2026-12-01");

    let mut items = paid["items"].clone();
    items
        .as_array_mut()
        .unwrap()
        .push(json!({ "description": "Egg", "unit_price": 8 }));
    let (_, more) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(more["total"], 33.0);
    assert_eq!(more["amount_paid"], 25.0);
    assert_eq!(more["balance"], 8.0);
    assert!(more["paid_at"].is_null(), "{more}");

    // "paid": true pays what's left.
    let (_, settled) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "items": more["items"], "paid": true, "paid_on": "2026-12-10" })),
    )
    .await;
    assert_eq!(settled["balance"], 0.0);
    assert_eq!(settled["payments"][1]["paid_on"], "2026-12-10");
    assert_eq!(settled["payments"].as_array().unwrap().len(), 2);
    assert_eq!(settled["payments"][1]["amount"], 8.0);
    assert!(settled["paid_at"].is_string());

    // Voiding one owes it again; it stays, voided.
    let last = settled["payments"][1]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/orders/{id}/payments/{last}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/orders/{id}/payments/{last}"),
        None,
    )
    .await;
    // Gone: payments are voided, never deleted.
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, owed) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments/{last}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{owed}");
    assert_eq!(owed["balance"], 8.0);
    assert!(owed["paid_at"].is_null());
    assert_eq!(owed["payments"].as_array().unwrap().len(), 2);
    assert!(owed["payments"][1]["voided_at"].is_string());
    assert_eq!(owed["payments"][1]["voided_by"], "alice");
    assert_eq!(owed["payments"][0]["voided_at"], Value::Null);
    assert_eq!(owed["payments"][0]["kind"], "payment");
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments/{last}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Checked.
    for bad in [json!({ "amount": 0 }), json!({ "amount": -5 })] {
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/orders/{id}/payments"),
            Some(bad),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A deleted method's payments keep its name.
    let venmo_id = venmo["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/payment-methods/{venmo_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["payments"][0]["method"], "Venmo");
}

/// A refund gives money back: it lowers what was paid, up to what was paid,
/// and the order is owed it again. Refunds and payments are voided, never
/// deleted.
#[tokio::test]
async fn a_refund_gives_money_back() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [{ "description": "Vase", "unit_price": 30 }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let pay = |body: Value| {
        let (app, id) = (app.clone(), id.clone());
        async move {
            call(
                &app,
                Method::POST,
                &format!("/orders/{id}/payments"),
                Some(body),
            )
            .await
        }
    };
    let (_, paid) = pay(json!({ "amount": 30, "method": "Cash", "paid_on": "2026-12-01" })).await;
    assert_eq!(paid["balance"], 0.0);
    assert!(paid["paid_at"].is_string());

    // More back than was paid is refused.
    let (status, body) = pay(json!({ "kind": "refund", "amount": 31 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, back) = pay(json!({ "kind": "refund", "amount": 10, "note": "Chipped" })).await;
    assert_eq!(status, StatusCode::CREATED, "{back}");
    assert_eq!(back["amount_paid"], 20.0);
    assert_eq!(back["balance"], 10.0);
    assert!(back["paid_at"].is_null());
    assert_eq!(back["payments"][1]["kind"], "refund");
    assert_eq!(back["payments"][1]["amount"], 10.0);

    // A payment a refund came out of can't be voided while the refund stands.
    let cash = back["payments"][0]["id"].as_str().unwrap().to_string();
    let refund = back["payments"][1]["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments/{cash}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments/{refund}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["amount_paid"], 30.0);
    assert_eq!(o["balance"], 0.0);
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["action"], "voided");
    assert_eq!(h[1]["action"], "created");
    assert_eq!(h[1]["changes"]["kind"], json!([null, "refund"]));
}

#[tokio::test]
async fn invoices_carry_the_business() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, s) = call(&app, Method::GET, "/orders/invoice", None).await;
    assert_eq!(
        s,
        json!({ "business_name": null, "business_details": null, "logo": null, "note": null,
                "payment_days": null })
    );
    let logo = "data:image/png;base64,iVBORw0KGgo=";
    let (status, s) = call(
        &app,
        Method::PUT,
        "/orders/invoice",
        Some(json!({
            "business_name": " Sam's Prints ",
            "business_details": "sam@example.com",
            "logo": logo,
            "note": "We appreciate your business!"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["business_name"], "Sam's Prints");
    assert_eq!(s["logo"], logo);
    let (_, theirs) = call(&bob, Method::GET, "/orders/invoice", None).await;
    assert!(theirs["business_name"].is_null());

    for bad in [
        "data:text/html;base64,PGI+",
        "javascript:alert(1)",
        "data:image/png;base64,<script>",
    ] {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/orders/invoice",
            Some(json!({ "logo": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let big = format!("data:image/png;base64,{}", "A".repeat(600 * 1024));
    let (status, _) = call(
        &app,
        Method::PUT,
        "/orders/invoice",
        Some(json!({ "logo": big })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // An order's own note.
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(
            json!({ "invoice_note": "Happy birthday, Dana!", "items": [{ "description": "Egg" }] }),
        ),
    )
    .await;
    assert_eq!(o["invoice_note"], "Happy birthday, Dana!");
}

/// A mail server on this machine that takes every email and keeps what it
/// was sent: its port and the emails.
async fn mail_catcher(refuse_sender: bool) -> (u16, Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let got = Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = got.clone();
    tokio::spawn(async move {
        loop {
            let Ok((s, _)) = listener.accept().await else {
                return;
            };
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut s = BufReader::new(s);
                s.get_mut().write_all(b"220 test\r\n").await.unwrap();
                let mut line = String::new();
                loop {
                    line.clear();
                    if s.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let cmd = line.to_uppercase();
                    let answer: &[u8] = if cmd.starts_with("EHLO") || cmd.starts_with("HELO") {
                        b"250 test\r\n"
                    } else if cmd.starts_with("DATA") {
                        s.get_mut().write_all(b"354 go\r\n").await.unwrap();
                        let mut mail = String::new();
                        loop {
                            line.clear();
                            s.read_line(&mut line).await.unwrap();
                            if line == ".\r\n" {
                                break;
                            }
                            mail.push_str(&line);
                        }
                        kept.lock().unwrap().push(mail);
                        b"250 kept\r\n"
                    } else if refuse_sender && cmd.starts_with("MAIL FROM") {
                        b"553 5.7.1 Sender address not owned by user\r\n"
                    } else if cmd.starts_with("QUIT") {
                        let _ = s.get_mut().write_all(b"221 bye\r\n").await;
                        return;
                    } else {
                        b"250 ok\r\n"
                    };
                    s.get_mut().write_all(answer).await.unwrap();
                }
            });
        }
    });
    (port, got)
}

/// An invoice (here a quote) emailed to a customer: sent from the server's address with
/// the business's name, replies to the account's address, the PDF attached,
/// and a line in the order's history.
#[tokio::test]
async fn invoices_are_emailed_as_a_pdf() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    call(
        &app,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    let (_, s) = call(&app, Method::GET, "/orders/email", None).await;
    assert_eq!(s["server_ready"], false);
    let (_, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase", "unit_price": 12 }] })),
    )
    .await;
    let id = order["id"].as_str().unwrap().to_string();
    let send = json!({
        "to": "pat@example.com",
        "subject": "Invoice #1",
        "text": "Thanks for your order!",
        "pdf": "JVBERi0xLjQKJSVFT0YK",
        "pdf_name": "Invoice 1.pdf"
    });
    let (status, e) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/email"),
        Some(send.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{e}");

    let (port, got) = mail_catcher(false).await;
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": "127.0.0.1", "smtp_port": port, "smtp_security": "none",
            "smtp_from": "Shop, LLC <rollcall@example.com>"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/admin/integrations/test-email",
        Some(json!({ "to": "me@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(got.lock().unwrap()[0].contains("Rollcall test email"));

    call(
        &app,
        Method::PUT,
        "/orders/invoice",
        Some(json!({ "business_name": "Sam's Prints" })),
    )
    .await;
    let (status, s) = call(
        &app,
        Method::PUT,
        "/orders/email",
        Some(
            json!({ "reply_to": "sam@example.com", "subject": "Invoice {number}",
                     "shipped_subject": "On its way", "pickup_message": " Come by after 5 " }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["server_ready"], true);
    assert_eq!(s["sent_from"], "Shop, LLC <rollcall@example.com>");
    assert_eq!(s["subject"], "Invoice {number}");
    assert_eq!(s["shipped_subject"], "On its way");
    assert_eq!(s["pickup_message"], "Come by after 5");
    assert_eq!(s["shipped_message"], Value::Null);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/orders/email",
        Some(json!({ "reply_to": "not an address" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    for (bad, why) in [
        (json!({ "to": "nobody" }), "address"),
        (json!({ "subject": " " }), "subject"),
        (json!({ "pdf": "PGh0bWw+" }), "not a PDF"),
    ] {
        let mut body = send.clone();
        for (k, v) in bad.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/orders/{id}/email"),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}");
    }

    let (status, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/email"),
        Some(send),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    let events = o["events"].as_array().unwrap();
    assert_eq!(
        events.last().unwrap()["note"],
        "Quote emailed to pat@example.com"
    );
    let mail = got.lock().unwrap()[1].clone();
    assert!(
        mail.contains("From: =?utf-8?b?U2FtJ3MgUHJpbnRz?= <rollcall@example.com>"),
        "{mail}"
    );
    assert!(mail.contains("Reply-To: sam@example.com"), "{mail}");
    assert!(mail.contains("To: pat@example.com"), "{mail}");
    assert!(mail.contains("Content-Type: application/pdf"), "{mail}");
    assert!(mail.contains("filename=\"Invoice 1.pdf\""), "{mail}");
    assert!(mail.contains("%PDF-1.4"), "{mail}");

    // A copy of the PDF that was sent is kept on the order.
    let (_, docs) = call(&app, Method::GET, &format!("/orders/{id}/documents"), None).await;
    assert_eq!(docs.as_array().unwrap().len(), 1, "{docs}");
    assert_eq!(docs[0]["kind"], "quote");
    assert_eq!(docs[0]["sent_to"], "pat@example.com");
    assert_eq!(docs[0]["actor_name"], "alice");

    // A reminder says so, and only while something is owed.
    let remind = json!({ "to": "pat@example.com", "subject": "Reminder", "text": "Please pay",
                         "kind": "reminder" });
    let path = format!("/orders/{id}/email");
    let (status, _) = call(&app, Method::POST, &path, Some(remind.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a quote owes nothing");
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    let (status, o) = call(&app, Method::POST, &path, Some(remind.clone())).await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(
        o["events"].as_array().unwrap().last().unwrap()["note"],
        "Payment reminder emailed to pat@example.com"
    );
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["action"], "reminded", "{h}");
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 12 })),
    )
    .await;
    let (status, _) = call(&app, Method::POST, &path, Some(remind)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "it's paid");

    // That it's shipped, once it is, and not that it's ready for pickup.
    let tell = |kind: &str| json!({ "to": "pat@example.com", "subject": "Your order", "text": "Hi", "kind": kind });
    let (status, _) = call(&app, Method::POST, &path, Some(tell("shipped"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "it hasn't shipped");
    for (to, kind, action) in [
        ("shipped", "shipped", "told_shipped"),
        ("pickup", "pickup", "told_pickup"),
    ] {
        call(
            &app,
            Method::POST,
            &format!("/orders/{id}/status"),
            Some(json!({ "status": to })),
        )
        .await;
        let (status, o) = call(&app, Method::POST, &path, Some(tell(kind))).await;
        assert_eq!(status, StatusCode::OK, "{o}");
        let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
        assert_eq!(h[0]["action"], action, "{h}");
    }
    let (status, _) = call(&app, Method::POST, &path, Some(tell("shipped"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "it waits for pickup now");
    let (_, etsy) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "shipped", "source": "Etsy", "items": [{ "description": "Vase", "unit_price": 1 }] })),
    )
    .await;
    let (status, e) = call(
        &app,
        Method::POST,
        &format!("/orders/{}/email", etsy["id"].as_str().unwrap()),
        Some(tell("shipped")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");

    // What goes wrong is said in plain words.
    let (refusing, _) = mail_catcher(true).await;
    for (port, says) in [
        (refusing, "won't send from Shop, LLC <rollcall@example.com>"),
        (1, "refused the connection"),
    ] {
        call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({
                "smtp_host": "127.0.0.1", "smtp_port": port, "smtp_security": "none",
                "smtp_from": "Shop, LLC <rollcall@example.com>"
            })),
        )
        .await;
        let (status, e) = call(
            &app,
            Method::POST,
            "/admin/integrations/test-email",
            Some(json!({ "to": "me@example.com" })),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            e["error"]["message"].as_str().unwrap().contains(says),
            "{e}"
        );
    }
    let (status, e) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({ "smtp_host": "127.0.0.1", "smtp_from": "Shop <nope>" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Send from needs an email address"),
        "{e}"
    );

    // Someone else's order can't be sent.
    let (bob, _) = as_user(&pool, "bob").await;
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/orders/{id}/email"),
        Some(json!({ "to": "x@example.com", "subject": "x", "text": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// When an order is to be paid by: from the customer's days, or else the
/// shop's, as it gets its invoice number.
#[tokio::test]
async fn an_order_says_when_to_pay_by() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let ok = async |method: Method, path: &str, body: Value| {
        let (status, v) = call(&app, method, path, Some(body)).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let item = json!([{ "description": "Vase", "unit_price": 12 }]);
    let in_days = |n: i64| {
        let day = chrono::Utc::now().date_naive() + chrono::Duration::days(n);
        json!(day.to_string())
    };

    // With no usual days there's no date.
    let o = ok(
        Method::POST,
        "/orders",
        json!({ "status": "confirmed", "items": item }),
    )
    .await;
    assert_eq!(o["payment_due_on"], Value::Null);

    for bad in [-1, 366] {
        let body = json!({ "payment_days": bad });
        let (status, _) = call(&app, Method::PUT, "/orders/invoice", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let s = ok(
        Method::PUT,
        "/orders/invoice",
        json!({ "payment_days": 14 }),
    )
    .await;
    assert_eq!(s["payment_days"], 14);

    // A quote gets it once it's confirmed, which its history says.
    let o = ok(Method::POST, "/orders", json!({ "items": item })).await;
    assert_eq!(o["payment_due_on"], Value::Null);
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    let o = ok(
        Method::POST,
        &format!("{path}/status"),
        json!({ "status": "confirmed" }),
    )
    .await;
    assert_eq!(o["payment_due_on"], in_days(14));
    let (_, h) = call(&app, Method::GET, &format!("{path}/history"), None).await;
    assert_eq!(
        h[0]["changes"]["payment_due_on"],
        json!([null, in_days(14)])
    );

    // Changed, kept when left out, and taken away.
    let o = ok(
        Method::PUT,
        &path,
        json!({ "items": item, "payment_due_on": "2027-03-01" }),
    )
    .await;
    assert_eq!(o["payment_due_on"], "2027-03-01");
    let o = ok(Method::PUT, &path, json!({ "items": item })).await;
    assert_eq!(o["payment_due_on"], "2027-03-01");
    let o = ok(
        Method::PUT,
        &path,
        json!({ "items": item, "payment_due_on": null }),
    )
    .await;
    assert_eq!(o["payment_due_on"], Value::Null);

    // One with a date of its own keeps it, and one paid already needs none.
    let o = ok(
        Method::POST,
        "/orders",
        json!({ "status": "confirmed", "items": item, "payment_due_on": "2027-02-01" }),
    )
    .await;
    assert_eq!(o["payment_due_on"], "2027-02-01");
    let o = ok(
        Method::POST,
        "/orders",
        json!({ "status": "confirmed", "items": item, "paid": true }),
    )
    .await;
    assert_eq!(o["payment_due_on"], Value::Null);

    // A customer's own days come first, 0 of them too.
    let c = ok(
        Method::POST,
        "/customers",
        json!({ "name": "Pat", "payment_days": 0 }),
    )
    .await;
    assert_eq!(c["payment_days"], 0);
    let who = format!("/customers/{}", c["id"].as_str().unwrap());
    let c = ok(Method::PUT, &who, json!({ "name": "Pat Doe" })).await;
    assert_eq!(c["payment_days"], 0, "left out, it stays");
    let theirs = json!({ "status": "confirmed", "items": item, "customer_id": c["id"] });
    let o = ok(Method::POST, "/orders", theirs.clone()).await;
    assert_eq!(o["payment_due_on"], in_days(0));
    let c = ok(
        Method::PUT,
        &who,
        json!({ "name": "Pat Doe", "payment_days": null }),
    )
    .await;
    assert_eq!(c["payment_days"], Value::Null);
    let o = ok(Method::POST, "/orders", theirs).await;
    assert_eq!(o["payment_due_on"], in_days(14));
}

/// A deposit is a percent of the order or an amount, asked for until the
/// payments cover it.
#[tokio::test]
async fn an_order_asks_for_a_deposit() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let ok = async |method: Method, path: &str, body: Value| {
        let (status, v) = call(&app, method, path, Some(body)).await;
        assert!(status.is_success(), "{path}: {status} {v}");
        v
    };
    let item = json!([{ "description": "Vase", "unit_price": 35.01 }]);
    let o = ok(Method::POST, "/orders", json!({ "items": item })).await;
    assert_eq!(o["deposit"], Value::Null);
    let path = format!("/orders/{}", o["id"].as_str().unwrap());

    for bad in [
        json!({}),
        json!({ "pct": 0 }),
        json!({ "pct": 101 }),
        json!({ "fixed": 0 }),
        json!({ "fixed": -5 }),
        json!({ "pct": 50, "fixed": 5 }),
    ] {
        let body = json!({ "items": item, "deposit": bad });
        let (status, _) = call(&app, Method::PUT, &path, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let o = ok(
        Method::PUT,
        &path,
        json!({ "items": item, "deposit": { "pct": 50 } }),
    )
    .await;
    assert_eq!(
        o["deposit"],
        json!({ "pct": 50.0, "fixed": null, "amount": 17.51, "due": 17.51 })
    );
    let (_, h) = call(&app, Method::GET, &format!("{path}/history"), None).await;
    assert_eq!(h[0]["changes"]["deposit"], json!([null, "50%"]));

    // Left out, it stays, and a copy of the order asks for it too.
    let o = ok(Method::PUT, &path, json!({ "items": item })).await;
    assert_eq!(o["deposit"]["pct"], 50.0);
    let copy = ok(Method::POST, &format!("{path}/duplicate"), json!({})).await;
    assert_eq!(copy["deposit"]["due"], 17.51);

    // A quote takes payments toward it.
    let pay = format!("{path}/payments");
    let o = ok(Method::POST, &pay, json!({ "amount": 10 })).await;
    assert_eq!(o["deposit"]["due"], 7.51);
    let o = ok(Method::POST, &pay, json!({ "amount": 10 })).await;
    assert_eq!(o["deposit"]["amount"], 17.51);
    assert_eq!(o["deposit"]["due"], 0.0);

    // An amount is at most what the order comes to, but is kept as typed.
    let o = ok(
        Method::PUT,
        &path,
        json!({ "items": item, "deposit": { "fixed": 50 } }),
    )
    .await;
    assert_eq!(
        o["deposit"],
        json!({ "pct": null, "fixed": 50.0, "amount": 35.01, "due": 15.01 })
    );
    let o = ok(
        Method::POST,
        &format!("{path}/status"),
        json!({ "status": "cancelled" }),
    )
    .await;
    assert_eq!(
        o["deposit"]["due"], 0.0,
        "nothing is asked of a cancelled one"
    );
    let o = ok(
        Method::PUT,
        &path,
        json!({ "items": item, "deposit": null }),
    )
    .await;
    assert_eq!(o["deposit"], Value::Null);
}

/// A member's invoice email goes out through the admin's mail account, so it
/// goes only to the order's customer, a few an hour, and with Orders on. A
/// PDF of a few MB (more than the 2 MB other requests take) still goes.
#[tokio::test]
async fn members_email_invoices_only_to_the_customer() {
    use base64::Engine;
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (port, got) = mail_catcher(false).await;
    call(
        &admin,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": "127.0.0.1", "smtp_port": port, "smtp_security": "none",
            "smtp_from": "Shop <rollcall@example.com>"
        })),
    )
    .await;

    let (bob, _) = as_user(&pool, "bob").await;
    let (_, customer) = call(
        &bob,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Pat" })),
    )
    .await;
    let customer_id = customer["id"].as_str().unwrap().to_string();
    let (_, order) = call(
        &bob,
        Method::POST,
        "/orders",
        Some(json!({
            "customer_id": customer_id,
            "items": [{ "description": "Vase", "unit_price": 12 }]
        })),
    )
    .await;
    let id = order["id"].as_str().unwrap().to_string();
    let path = format!("/orders/{id}/email");
    let to = |addr: &str| json!({ "to": addr, "subject": "Invoice #1", "text": "Thanks!" });

    // Orders is off for Bob.
    let (status, _) = call(&bob, Method::POST, &path, Some(to("pat@example.com"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    call(
        &bob,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;

    // Pat has no address yet; then only Pat's address will do.
    let (status, e) = call(&bob, Method::POST, &path, Some(to("pat@example.com"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    call(
        &bob,
        Method::PUT,
        &format!("/customers/{customer_id}"),
        Some(json!({ "name": "Pat", "email": "Pat@Example.com" })),
    )
    .await;
    let (status, e) = call(&bob, Method::POST, &path, Some(to("someone@example.org"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(got.lock().unwrap().is_empty());

    // A 1.6 MB PDF goes.
    let mut pdf = b"%PDF-1.4\n".to_vec();
    pdf.resize(1_600_000, b'0');
    let mut body = to("pat@example.com");
    body["pdf"] = json!(base64::engine::general_purpose::STANDARD.encode(&pdf));
    let (status, e) = call(&bob, Method::POST, &path, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{e}");

    // 20 an hour, then a wait.
    for _ in 1..20 {
        let (status, e) = call(&bob, Method::POST, &path, Some(to("pat@example.com"))).await;
        assert_eq!(status, StatusCode::OK, "{e}");
    }
    let (status, e) = call(&bob, Method::POST, &path, Some(to("pat@example.com"))).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{e}");
    assert_eq!(got.lock().unwrap().len(), 20);

    // A failure doesn't show a member the admin's mail server.
    call(
        &admin,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": "127.0.0.1", "smtp_port": 1, "smtp_security": "none",
            "smtp_from": "Shop <rollcall@example.com>"
        })),
    )
    .await;
    let (carol, _) = as_user(&pool, "carol").await;
    call(
        &carol,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    let (_, c) = call(
        &carol,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Lee", "email": "lee@example.com" })),
    )
    .await;
    let (_, o) = call(
        &carol,
        Method::POST,
        "/orders",
        Some(
            json!({ "customer_id": c["id"], "items": [{ "description": "Cup", "unit_price": 3 }] }),
        ),
    )
    .await;
    let (status, e) = call(
        &carol,
        Method::POST,
        &format!("/orders/{}/email", o["id"].as_str().unwrap()),
        Some(to("lee@example.com")),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{e}");
    let says = e["error"]["message"].as_str().unwrap();
    assert!(!says.contains("127.0.0.1"), "{says}");
}

/// Sends these requests at the same moment, each from its own task, and
/// returns what each got back.
async fn orders_at_once(
    app: &Router,
    requests: Vec<(Method, String, Option<Value>)>,
) -> Vec<(StatusCode, Value)> {
    let start = Arc::new(tokio::sync::Barrier::new(requests.len()));
    let tasks: Vec<_> = requests
        .into_iter()
        .map(|(method, uri, body)| {
            let (app, start) = (app.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                call(&app, method, &uri, body).await
            })
        })
        .collect();
    let mut out = Vec::new();
    for t in tasks {
        out.push(t.await.unwrap());
    }
    out
}

/// Payments, new orders and "paid" sent at the same moment (two tabs, a
/// double tap, an assistant and the page) all go through, each once: none
/// is lost to "database is locked", and none reads a balance another is
/// about to change. Runs on several threads so the requests really overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn order_writes_at_the_same_moment_all_count_once() {
    let pool = test_db().await;
    let app = app(pool).await;
    let order = json!({ "items": [ { "description": "Vase", "quantity": 1, "unit_price": 40 } ] });

    // Six new orders at once get six different numbers.
    let made = orders_at_once(
        &app,
        (0..6)
            .map(|_| (Method::POST, "/orders".to_string(), Some(order.clone())))
            .collect(),
    )
    .await;
    let mut numbers: Vec<i64> = made
        .iter()
        .map(|(status, o)| {
            assert_eq!(*status, StatusCode::CREATED, "{o}");
            o["number"].as_i64().unwrap()
        })
        .collect();
    numbers.sort();
    assert_eq!(numbers, vec![1, 2, 3, 4, 5, 6]);
    let id = made[0].1["id"].as_str().unwrap().to_string();

    // Four payments of $5 at once: all four are kept.
    let paid = orders_at_once(
        &app,
        (0..4)
            .map(|_| {
                (
                    Method::POST,
                    format!("/orders/{id}/payments"),
                    Some(json!({ "amount": 5 })),
                )
            })
            .collect(),
    )
    .await;
    for (status, o) in &paid {
        assert_eq!(*status, StatusCode::CREATED, "{o}");
    }
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["payments"].as_array().unwrap().len(), 4, "{o}");

    // "Paid" five times at once pays the $20 left once, not five times.
    let mut paid_body = order.clone();
    paid_body["paid"] = json!(true);
    let marked = orders_at_once(
        &app,
        (0..5)
            .map(|_| {
                (
                    Method::PUT,
                    format!("/orders/{id}"),
                    Some(paid_body.clone()),
                )
            })
            .collect(),
    )
    .await;
    for (status, o) in &marked {
        assert_eq!(*status, StatusCode::OK, "{o}");
    }
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    let payments = o["payments"].as_array().unwrap();
    assert_eq!(payments.len(), 5, "{o}");
    let total: f64 = payments.iter().map(|p| p["amount"].as_f64().unwrap()).sum();
    assert_eq!(total, 40.0, "{o}");
    assert!(o["paid_at"].is_string(), "{o}");
}

/// A plate that made pieces for two orders charges each its share of the
/// filament, by pieces, not the whole plate to both.
#[tokio::test]
async fn a_shared_print_is_charged_by_pieces() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Plate of 4", "filaments": [{ "spool_id": spool["id"], "grams": 100 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let mut ids = Vec::new();
    for pieces in [1, 3] {
        let (_, o) = call(
            &app,
            Method::POST,
            "/orders",
            Some(json!({ "items": [{ "description": "Clip", "quantity": pieces, "unit_price": 5 }] })),
        )
        .await;
        let (id, item) = (
            o["id"].as_str().unwrap().to_string(),
            o["items"][0]["id"].as_str().unwrap().to_string(),
        );
        let (status, linked) = call(
            &app,
            Method::POST,
            &format!("/orders/{id}/items/{item}/prints"),
            Some(json!({ "print_id": print["id"], "pieces": pieces })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{linked}");
        ids.push(id);
    }
    let (_, one) = call(&app, Method::GET, &format!("/orders/{}", ids[0]), None).await;
    let (_, three) = call(&app, Method::GET, &format!("/orders/{}", ids[1]), None).await;
    assert_eq!(one["grams"], 25.0, "{one}");
    assert_eq!(three["grams"], 75.0, "{three}");
    let (a, b) = (
        one["cost"].as_f64().unwrap(),
        three["cost"].as_f64().unwrap(),
    );
    assert!(a > 0.0 && (b - 3.0 * a).abs() < 0.02, "{a} {b}");
}

/// An order's day can be set, and an edit that leaves it out keeps it.
#[tokio::test]
async fn an_order_keeps_the_day_it_was_ordered() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "ordered_on": "2025-11-30", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(o["ordered_on"], "2025-11-30");
    let id = o["id"].as_str().unwrap().to_string();
    let (status, o) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "notes": "Gift", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(o["ordered_on"], "2025-11-30");
    let (_, o) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "ordered_on": "2025-12-01", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(o["ordered_on"], "2025-12-01");
}

/// A print that used spools bought in two currencies leaves the cost of
/// an order in one of them unknown, rather than counting only its own
/// currency and showing a profit too high.
#[tokio::test]
async fn a_print_costing_two_currencies_leaves_the_cost_unknown() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut spools = Vec::new();
    for (color, hex, currency) in [("Red", "#FF0000", "USD"), ("Blue", "#0000FF", "EUR")] {
        let mut body = new_spool(color, hex, 1000.0);
        body["status"] = json!("active");
        body["currency"] = json!(currency);
        let (status, made) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        spools.push(made["id"].clone());
    }
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Two colours", "filaments": [
            { "spool_id": spools[0], "grams": 100 },
            { "spool_id": spools[1], "grams": 100 }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "currency": "USD", "items": [{ "description": "Flag", "unit_price": 30 }] })),
    )
    .await;
    let (id, item) = (
        o["id"].as_str().unwrap().to_string(),
        o["items"][0]["id"].as_str().unwrap().to_string(),
    );
    let (status, linked) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/items/{item}/prints"),
        Some(json!({ "print_id": print["id"], "pieces": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!(linked["cost"], Value::Null, "{linked}");
    assert_eq!(linked["profit"], Value::Null, "{linked}");
}

/// A save from a page opened before the order last changed is refused,
/// instead of putting back what the page showed: the order's version says
/// which state it was made from. A save without a version isn't checked.
#[tokio::test]
async fn a_save_from_a_stale_page_is_refused() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase" }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let opened = o["version"].as_i64().unwrap();

    // Saved from the page as it was: fine, and the version moves on.
    let (status, saved) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "version": opened, "notes": "Blue", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let now = saved["version"].as_i64().unwrap();
    assert!(now > opened, "{saved}");

    // Another page moves it on; the first page's next save is refused and
    // changes nothing.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, refused) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "version": now, "status": "quote", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["status"], "confirmed");
    assert_eq!(o["notes"], "Blue");
    assert!(o["version"].as_i64().unwrap() > now);

    // A payment moves it on too.
    let before = o["version"].as_i64().unwrap();
    let (status, paid) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{paid}");
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert!(o["version"].as_i64().unwrap() > before);

    // Without a version, as from a script, a save isn't checked.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "notes": "Red", "items": [{ "description": "Vase" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// An order can bill one of the customer's addresses and ship to another.
/// Its invoice keeps both once it's confirmed, an address an order bills
/// is archived rather than deleted, and someone else's address is refused.
#[tokio::test]
async fn an_order_bills_one_address_and_ships_to_another() {
    let app = app(test_db().await).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Maple & Co.",
            "addresses": [
                { "label": "Shop", "line1": "4 High St" },
                { "label": "Office", "recipient": "Accounts", "line1": "9 Dock Rd" }
            ]
        })),
    )
    .await;
    let cid = c["id"].as_str().unwrap().to_string();
    let shop = c["addresses"][0]["id"].as_str().unwrap().to_string();
    let office = c["addresses"][1]["id"].as_str().unwrap().to_string();
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(
            json!({ "customer_id": cid, "address_id": shop, "billing_address_id": office,
                     "status": "confirmed",
                     "items": [{ "description": "Sign", "unit_price": 30 }] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let id = o["id"].as_str().unwrap().to_string();
    assert_eq!(o["billing_address_id"], office.as_str());
    assert_eq!(o["billing_address"]["line1"], "9 Dock Rd");
    assert_eq!(o["customer_details"]["address"]["line1"], "4 High St");
    assert_eq!(o["customer_details"]["billing"]["recipient"], "Accounts");

    // Kept as it was when the office moves.
    call(
        &app,
        Method::PUT,
        &format!("/customers/{cid}/addresses/{office}"),
        Some(json!({ "label": "Office", "recipient": "Accounts", "line1": "1 New Rd" })),
    )
    .await;
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["customer_details"]["billing"]["line1"], "9 Dock Rd");

    // Deleted, it is archived: the order still bills it.
    let (_, c) = call(
        &app,
        Method::DELETE,
        &format!("/customers/{cid}/addresses/{office}"),
        None,
    )
    .await;
    assert_eq!(c["addresses"].as_array().unwrap().len(), 1, "{c}");
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["billing_address_id"], office.as_str());

    // Another customer's address isn't one to bill.
    let (_, other) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Robin", "addresses": [{ "label": "Home", "line1": "2 Lane" }] })),
    )
    .await;
    let theirs = other["addresses"][0]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": cid, "billing_address_id": theirs,
                     "items": [{ "description": "Sign", "unit_price": 30 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A quote shows its customer as they are now; once the order is confirmed
/// it keeps their name, email, phone and address as they were, whatever
/// happens to the customer, until you ask for their current details.
#[tokio::test]
async fn a_confirmed_order_keeps_its_customers_details() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, dana) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Dana", "email": "dana@example.com", "phone": "555-0100" })),
    )
    .await;
    let dana_id = dana["id"].as_str().unwrap().to_string();
    let (_, dana) = call(
        &app,
        Method::POST,
        &format!("/customers/{dana_id}/addresses"),
        Some(json!({ "label": "Home", "line1": "12 Maple Street", "city": "Springfield" })),
    )
    .await;
    let home = dana["addresses"][0]["id"].as_str().unwrap().to_string();
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": dana_id, "address_id": home,
                     "items": [{ "description": "Vase", "unit_price": 10 }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let rename = |name: &'static str, email: &'static str, street: &'static str| {
        let (app, dana_id, home) = (app.clone(), dana_id.clone(), home.clone());
        async move {
            let (s, _) = call(
                &app,
                Method::PUT,
                &format!("/customers/{dana_id}"),
                Some(json!({ "name": name, "email": email, "phone": "555-0100" })),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let (s, _) = call(
                &app,
                Method::PUT,
                &format!("/customers/{dana_id}/addresses/{home}"),
                Some(json!({ "label": "Home", "line1": street, "city": "Springfield" })),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
        }
    };
    let details = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/orders/{id}"), None)
                .await
                .1["customer_details"]
                .clone()
        }
    };

    // A quote follows the customer.
    assert_eq!(details(id.clone()).await["copied_at"], Value::Null);
    rename("Dana Smith", "dana@smith.example", "14 Maple Street").await;
    let d = details(id.clone()).await;
    assert_eq!(d["name"], "Dana Smith");
    assert_eq!(d["email"], "dana@smith.example");
    assert_eq!(d["phone"], "555-0100");
    assert_eq!(d["address"]["line1"], "14 Maple Street");

    // Confirmed, it keeps them as they were.
    let (s, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_ne!(details(id.clone()).await["copied_at"], Value::Null);
    rename("Dana Jones", "dana@jones.example", "1 Oak Road").await;
    let (_, o) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["customer_name"], "Dana Smith");
    let d = &o["customer_details"];
    assert_eq!(d["name"], "Dana Smith");
    assert_eq!(d["email"], "dana@smith.example");
    assert_eq!(d["address"]["line1"], "14 Maple Street");

    // Until you ask for the current ones, which its history keeps.
    let (s, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/customer-details"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{o}");
    assert_eq!(o["customer_details"]["name"], "Dana Jones");
    assert_eq!(o["customer_details"]["address"]["line1"], "1 Oak Road");
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["action"], "details_refreshed", "{h}");
    assert_eq!(h[0]["changes"]["name"], json!(["Dana Smith", "Dana Jones"]));

    // The customer's address gone, the order still has it.
    let (s, _) = call(
        &app,
        Method::DELETE,
        &format!("/customers/{dana_id}/addresses/{home}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let d = details(id.clone()).await;
    assert_eq!(d["name"], "Dana Jones");
    assert_eq!(d["address"]["city"], "Springfield");

    // An order made confirmed has them from the start.
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Sam" })),
    )
    .await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": sam["id"], "status": "confirmed",
                     "items": [{ "description": "Cup", "unit_price": 4 }] })),
    )
    .await;
    assert_eq!(o["customer_details"]["name"], "Sam");
    assert_ne!(o["customer_details"]["copied_at"], Value::Null);
    assert_eq!(o["customer_details"]["address"], Value::Null);
}

/// Every change to an order and its payments is kept: who made it, when,
/// and each field before and after. A save that changes nothing adds
/// nothing, and the history outlives the order.
#[tokio::test]
async fn an_order_keeps_its_history() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let me: uuid::Uuid = pool
        .scalar(rollcall::db::q(
            "SELECT id FROM users WHERE username = 'tester'",
        ))
        .await
        .unwrap();
    let history = |id: String| {
        let app = app.clone();
        async move {
            let (status, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
            assert_eq!(status, StatusCode::OK, "{h}");
            h.as_array().unwrap().clone()
        }
    };
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase", "unit_price": 10 }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let h = history(id.clone()).await;
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!(h[0]["action"], "created");
    assert_eq!(h[0]["entity"], "order");
    assert_eq!(h[0]["actor_id"], me.to_string());
    assert_eq!(h[0]["actor_name"], "tester");
    assert_eq!(h[0]["via"], Value::Null);
    assert_eq!(h[0]["changes"]["status"], json!([null, "quote"]));

    // A change says what it was; the same save again adds nothing.
    let body = json!({ "notes": "Blue", "items": [{ "id": o["items"][0]["id"], "description": "Vase", "unit_price": 12 }] });
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::PUT, &format!("/orders/{id}"), Some(body)).await;
    assert_eq!(status, StatusCode::OK);
    let h = history(id.clone()).await;
    assert_eq!(h.len(), 2, "{h:?}");
    // Newest first.
    assert_eq!(h[0]["action"], "changed");
    assert_eq!(h[0]["changes"]["notes"], json!([null, "Blue"]));
    assert_eq!(h[0]["changes"]["items"][0][0]["unit_price"], 10.0);
    assert_eq!(h[0]["changes"]["items"][1][0]["unit_price"], 12.0);
    assert_eq!(h[0]["changes"].get("status"), None);

    // Its status, and a payment made and taken back.
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "confirmed", "note": "Paid" })),
    )
    .await;
    let (_, paid) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 5, "method": "Cash", "paid_on": "2026-12-20" })),
    )
    .await;
    let payment = paid["payments"][0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/payments/{payment}/void"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let h = history(id.clone()).await;
    assert_eq!(h.len(), 5, "{h:?}");
    assert_eq!(h[2]["action"], "status");
    assert_eq!(h[2]["changes"]["status"], json!(["quote", "confirmed"]));
    assert_eq!(h[2]["changes"]["note"], json!([null, "Paid"]));
    assert_eq!(h[1]["entity"], "payment");
    assert_eq!(h[1]["action"], "created");
    assert_eq!(h[1]["changes"]["amount"], json!([null, 5.0]));
    assert_eq!(h[1]["changes"]["method"], json!([null, "Cash"]));
    assert_eq!(h[0]["entity"], "payment");
    assert_eq!(h[0]["action"], "voided");
    assert_eq!(h[0]["changes"]["voided"], json!([false, true]));
    assert_eq!(h[0]["changes"]["amount"], json!([5.0, 5.0]));

    // Archiving it is kept too.
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    let (status, _) = call(&app, Method::POST, &format!("/orders/{id}/archive"), None).await;
    assert_eq!(status, StatusCode::OK);
    let h = history(id.clone()).await;
    assert_eq!(h.len(), 7, "{h:?}");
    assert_eq!(h[0]["action"], "archived");
}

/// An order is never deleted: once it's done with, it's archived, which
/// hides it from the lists until it's unarchived. Its number is never
/// given to another order.
#[tokio::test]
async fn an_order_is_archived_not_deleted() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let new = || {
        let app = app.clone();
        async move {
            let (_, o) = call(
                &app,
                Method::POST,
                "/orders",
                Some(json!({ "status": "confirmed", "items": [{ "description": "Vase" }] })),
            )
            .await;
            o
        }
    };
    let o = new().await;
    let id = o["id"].as_str().unwrap().to_string();
    assert_eq!(o["archived_at"], Value::Null);

    let (status, _) = call(&app, Method::DELETE, &format!("/orders/{id}"), None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

    // Still being made: finished or cancelled first.
    let (status, body) = call(&app, Method::POST, &format!("/orders/{id}/archive"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    call(
        &app,
        Method::POST,
        &format!("/orders/{id}/status"),
        Some(json!({ "status": "completed" })),
    )
    .await;
    let (status, o) = call(&app, Method::POST, &format!("/orders/{id}/archive"), None).await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_ne!(o["archived_at"], Value::Null);
    let (_, list) = call(&app, Method::GET, "/orders", None).await;
    assert_ne!(list[0]["archived_at"], Value::Null);

    let (status, o) = call(&app, Method::POST, &format!("/orders/{id}/unarchive"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(o["archived_at"], Value::Null);
    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["action"], "unarchived");
    assert_eq!(h[1]["action"], "archived");

    // Even if the newest order's row goes (an older backup, say), its
    // number isn't given out again.
    let second = new().await;
    assert_eq!(second["number"], 2);
    pool.run(
        rollcall::db::q("DELETE FROM orders WHERE id = $1")
            .bind(uuid::Uuid::parse_str(second["id"].as_str().unwrap()).unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(new().await["number"], 3);
}

/// A print whose pieces you set charges an order only its pieces out of
/// those: 1 earring of a plate of 14 is 1/14 of it. Without them it is as
/// before, also when Rollcall found the objects on the plate, and pieces
/// linked beyond them win.
#[tokio::test]
async fn a_plate_of_pieces_charges_an_order_its_share() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let (_, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(
            json!({ "name": "Earrings", "filaments": [{ "spool_id": spool["id"], "grams": 140 }] }),
        ),
    )
    .await;
    let pid = print["id"].as_str().unwrap().to_string();
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Earring", "quantity": 1, "unit_price": 5 }] })),
    )
    .await;
    let (id, item) = (
        o["id"].as_str().unwrap().to_string(),
        o["items"][0]["id"].as_str().unwrap().to_string(),
    );
    let (status, linked) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/items/{item}/prints"),
        Some(json!({ "print_id": pid, "pieces": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    // No count on the print: the order takes all of it, as before.
    assert_eq!(linked["grams"], 140.0, "{linked}");
    let whole = linked["cost"].as_f64().unwrap();
    assert!(whole > 0.0, "{linked}");
    assert_eq!(linked["items"][0]["prints"][0]["plate_pieces"], json!(null));
    assert_eq!(linked["items"][0]["prints"][0]["share_grams"], 140.0);

    // Objects Rollcall found are a suggestion: the order still takes all
    // of it, and the link says how many there are.
    pool.run(
        rollcall::db::q("UPDATE prints SET objects = 14 WHERE id = $1")
            .bind(uuid::Uuid::parse_str(&pid).unwrap()),
    )
    .await
    .unwrap();
    let (_, one) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(one["grams"], 140.0, "{one}");
    assert_eq!(one["items"][0]["prints"][0]["plate_objects"], 14, "{one}");
    assert_eq!(one["items"][0]["prints"][0]["plate_pieces"], json!(null));

    let set = |pieces: Value| {
        let app = app.clone();
        let pid = pid.clone();
        async move {
            call(
                &app,
                Method::PUT,
                &format!("/prints/{pid}"),
                Some(json!({ "project_id": null, "outcome": "success", "pieces": pieces })),
            )
            .await
        }
    };
    // Used as its pieces (what "Use as pieces" sends), they share the plate.
    let (status, p) = set(json!(14)).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["objects"], 14, "{p}");
    let (_, one) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(one["grams"], 10.0, "{one}");
    assert_eq!(one["items"][0]["prints"][0]["plate_objects"], json!(null));
    let share = one["cost"].as_f64().unwrap();
    assert!((share * 14.0 - whole).abs() < 0.02, "{share} {whole}");
    let line = &one["items"][0]["prints"][0];
    assert_eq!(line["plate_pieces"], 14, "{one}");
    assert_eq!(line["share_grams"], 10.0, "{one}");
    assert_eq!(line["grams"], 140.0, "{one}");

    // More pieces linked than the count: the linked pieces win.
    let (_, o2) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Earring", "quantity": 19, "unit_price": 5 }] })),
    )
    .await;
    let (id2, item2) = (
        o2["id"].as_str().unwrap().to_string(),
        o2["items"][0]["id"].as_str().unwrap().to_string(),
    );
    call(
        &app,
        Method::POST,
        &format!("/orders/{id2}/items/{item2}/prints"),
        Some(json!({ "print_id": pid, "pieces": 19 })),
    )
    .await;
    let (_, one) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(one["grams"], 7.0, "{one}");
    assert_eq!(one["items"][0]["prints"][0]["plate_pieces"], 20, "{one}");
    call(
        &app,
        Method::DELETE,
        &format!("/orders/{id2}/items/{item2}/prints/{pid}"),
        None,
    )
    .await;

    // Cleared, it is as before again.
    let (status, p) = set(json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["pieces"], json!(null), "{p}");
    let (_, one) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(one["grams"], 140.0, "{one}");
}

/// One print counted toward two items of the same order, with a count of
/// the pieces on its plate: the order takes both items' pieces out of it,
/// once, and each link shows its own share.
#[tokio::test]
async fn two_items_of_one_order_share_a_plate_by_its_count() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let (_, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Mixed plate", "filaments": [{ "spool_id": spool["id"], "grams": 100 }] })),
    )
    .await;
    let pid = print["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{pid}"),
        Some(json!({ "project_id": null, "outcome": "success", "pieces": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [
            { "description": "Earring", "quantity": 2, "unit_price": 5 },
            { "description": "Ring", "quantity": 3, "unit_price": 5 }
        ] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    for (i, pieces) in [(0, 2), (1, 3)] {
        let item = o["items"][i]["id"].as_str().unwrap();
        let (status, linked) = call(
            &app,
            Method::POST,
            &format!("/orders/{id}/items/{item}/prints"),
            Some(json!({ "print_id": pid, "pieces": pieces })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{linked}");
    }
    let (_, order) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(order["grams"], 50.0, "{order}");
    let link = |i: usize| order["items"][i]["prints"][0].clone();
    assert_eq!(link(0)["plate_pieces"], 10, "{order}");
    assert_eq!(link(0)["share_grams"], 20.0, "{order}");
    assert_eq!(link(1)["share_grams"], 30.0, "{order}");
}

/// A model sliced into several plates is printed one plate at a time: each
/// print counted toward the item is one plate, and a piece is printed only
/// once all its plates are.
#[tokio::test]
async fn a_piece_of_several_plates_is_printed_once_every_plate_is() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let (status, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Castle", "quantity": 2, "plates": 3, "unit_price": 40 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    assert_eq!(o["items"][0]["plates"], 3, "{o}");
    assert_eq!(o["items"][0]["plates_printed"], 0, "{o}");
    let id = o["id"].as_str().unwrap().to_string();
    let item = o["items"][0]["id"].as_str().unwrap().to_string();
    let mut last = json!(null);
    for plate in 1..=4 {
        let (_, print) = call(
            &app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "name": format!("Castle plate {plate}"),
                         "filaments": [{ "spool_id": spool["id"], "grams": 10 }] })),
        )
        .await;
        let (status, linked) = call(
            &app,
            Method::POST,
            &format!("/orders/{id}/items/{item}/prints"),
            Some(json!({ "print_id": print["id"] })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{linked}");
        if plate == 2 {
            // Two plates of three: nothing is printed yet.
            assert_eq!(linked["items"][0]["printed"], 0, "{linked}");
            assert_eq!(linked["items"][0]["plates_printed"], 2, "{linked}");
            assert_eq!(linked["printed"], 0, "{linked}");
        }
        last = linked;
    }
    // Four plates: the first castle, and one plate of the second.
    assert_eq!(last["items"][0]["printed"], 1, "{last}");
    assert_eq!(last["items"][0]["plates_printed"], 4, "{last}");
    assert_eq!(last["printed"], 1, "{last}");
    assert_eq!(last["pieces"], 2, "{last}");

    // Saving the order without saying the plates keeps them.
    let (status, saved) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(json!({ "items": [{ "id": item, "description": "Castle", "quantity": 2, "unit_price": 40 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["items"][0]["plates"], 3, "{saved}");
    assert_eq!(saved["items"][0]["printed"], 1, "{saved}");

    // Down to two plates, the four printed make both castles.
    let (_, fewer) = call(
        &app,
        Method::PUT,
        &format!("/orders/{id}"),
        Some(
            json!({ "items": [{ "id": item, "description": "Castle", "quantity": 2, "plates": 2,
                                 "unit_price": 40 }] }),
        ),
    )
    .await;
    assert_eq!(fewer["items"][0]["printed"], 2, "{fewer}");

    // An item left alone has one plate.
    let (_, plain) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Clip" }] })),
    )
    .await;
    assert_eq!(plain["items"][0]["plates"], 1, "{plain}");

    for plates in [0, 101] {
        let (status, r) = call(
            &app,
            Method::POST,
            "/orders",
            Some(json!({ "items": [{ "description": "A", "plates": plates }] })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{plates}: {r}");
    }
}

/// A customer's order count and spending come from their orders' totals.
#[tokio::test]
async fn a_customer_counts_its_orders_and_spending() {
    let app = app(test_db().await).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Pat" })),
    )
    .await;
    let customer_id = c["id"].as_str().unwrap().to_string();
    let (_, other) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Lee" })),
    )
    .await;
    // A quote counts as an order but not as spending; a confirmed one adds
    // its total, discount, shipping and tax included.
    for (who, status, item) in [
        (&customer_id, "quote", 100),
        (&customer_id, "confirmed", 10),
        (&customer_id, "cancelled", 50),
        (&other["id"].as_str().unwrap().to_string(), "confirmed", 7),
    ] {
        let (st, _) = call(
            &app,
            Method::POST,
            "/orders",
            Some(json!({
                "customer_id": who, "status": status,
                "discount": 2, "shipping": 5, "tax": 1,
                "items": [{ "description": "Vase", "quantity": 2, "unit_price": item }]
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    let (_, c) = call(
        &app,
        Method::GET,
        &format!("/customers/{customer_id}"),
        None,
    )
    .await;
    assert_eq!(c["order_count"], 3);
    assert_eq!(c["spent"]["USD"], 24.0);
    let (_, all) = call(&app, Method::GET, "/customers", None).await;
    let all = all.as_array().unwrap();
    let pat = all.iter().find(|x| x["name"] == "Pat").unwrap();
    assert_eq!(pat["order_count"], 3);
    assert_eq!(pat["spent"], c["spent"]);
    let lee = all.iter().find(|x| x["name"] == "Lee").unwrap();
    assert_eq!(lee["order_count"], 1);
    assert_eq!(lee["spent"]["USD"], 18.0);
}

/// One address ships by default and one bills by default: the oldest until
/// another is chosen, and choosing one unmarks the one before. A country is
/// kept as its two-letter code.
#[tokio::test]
async fn a_customer_has_default_addresses() {
    let app = app(test_db().await).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Robin",
            "addresses": [
                { "label": "Home", "line1": "4 High St", "country_code": "gb" },
                { "label": "Work", "line1": "9 Dock Rd" }
            ]
        })),
    )
    .await;
    let id = c["id"].as_str().unwrap().to_string();
    let home = c["addresses"][0]["id"].as_str().unwrap().to_string();
    let work = c["addresses"][1]["id"].as_str().unwrap().to_string();
    assert_eq!(c["addresses"][0]["country_code"], "GB");
    assert_eq!(c["addresses"][0]["ships_default"], true);
    assert_eq!(c["addresses"][0]["bills_default"], true);
    assert_eq!(c["addresses"][1]["ships_default"], false);

    // Work becomes where it ships; Home still bills.
    let (status, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}/addresses/{work}"),
        Some(json!({ "label": "Work", "line1": "9 Dock Rd", "ships_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    let by = |c: &Value, a: &str, f: &str| {
        c["addresses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == a)
            .unwrap()[f]
            .clone()
    };
    assert_eq!(by(&c, &work, "ships_default"), true);
    assert_eq!(by(&c, &home, "ships_default"), false);
    assert_eq!(by(&c, &home, "bills_default"), true);
    assert_eq!(by(&c, &work, "bills_default"), false);
    // Left out, it stays as it was; the country too is changed only when sent.
    let (_, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}/addresses/{home}"),
        Some(json!({ "label": "Home", "line1": "5 High St", "country_code": "GB" })),
    )
    .await;
    assert_eq!(by(&c, &work, "ships_default"), true);
    assert_eq!(by(&c, &home, "line1"), "5 High St");

    // A code has two letters.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/customers/{id}/addresses"),
        Some(json!({ "label": "Cabin", "line1": "1 Road", "country_code": "USA" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A business has its name in `company`, and `name` is who to deal with
/// there, or the business again when no one is given. Orders lead with the
/// business; an order past Quote keeps it with the rest.
#[tokio::test]
async fn a_customer_can_be_a_business() {
    let app = app(test_db().await).await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Jo", "kind": "business" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "", "kind": "business", "company": " Maple & Co. " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    assert_eq!(c["kind"], "business");
    assert_eq!(c["company"], "Maple & Co.");
    assert_eq!(c["name"], "Maple & Co.");
    let id = c["id"].as_str().unwrap().to_string();
    // A contact; left out, the kind and business stay.
    let (_, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}"),
        Some(json!({ "name": "Jo Park" })),
    )
    .await;
    assert_eq!(
        (c["kind"].clone(), c["company"].clone()),
        (json!("business"), json!("Maple & Co."))
    );
    assert_eq!(c["name"], "Jo Park");
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": id, "status": "confirmed",
                     "items": [{ "description": "Sign", "unit_price": 30 }] })),
    )
    .await;
    assert_eq!(o["customer_name"], "Maple & Co.", "{o}");
    assert_eq!(o["customer_details"]["company"], "Maple & Co.");
    assert_eq!(o["customer_details"]["name"], "Jo Park");
    // A person has no business.
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Robin", "company": "Ignored Ltd" })),
    )
    .await;
    assert_eq!(
        (c["kind"].clone(), c["company"].clone()),
        (json!("person"), Value::Null)
    );
}

/// Merging one customer into another moves their orders, addresses and
/// Etsy ids to the one kept, fills what it lacks, adds their notes, and
/// removes them. It can't merge someone into themselves or someone else's.
#[tokio::test]
async fn a_customer_is_merged_into_another() {
    let app = app(test_db().await).await;
    let (_, keep) = call(
        &app,
        Method::POST,
        "/customers",
        Some(
            json!({ "name": "Sam Lee", "email": "sam@example.com", "notes": "Likes blue",
                     "addresses": [{ "label": "Home", "line1": "4 High St" }] }),
        ),
    )
    .await;
    let (_, gone) = call(
        &app,
        Method::POST,
        "/customers",
        Some(
            json!({ "name": "Samuel Lee", "email": "SAM@example.com", "phone": "555-0142",
                     "notes": "Pays by Venmo",
                     "addresses": [{ "label": "Work", "line1": "9 Dock Rd" }] }),
        ),
    )
    .await;
    let keep_id = keep["id"].as_str().unwrap().to_string();
    let gone_id = gone["id"].as_str().unwrap().to_string();
    let work = gone["addresses"][0]["id"].as_str().unwrap().to_string();
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(
            json!({ "customer_id": gone_id, "address_id": work, "status": "confirmed",
                     "items": [{ "description": "Sign", "unit_price": 30 }] }),
        ),
    )
    .await;
    let order = o["id"].as_str().unwrap().to_string();

    // Not into themselves.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/customers/{keep_id}/merge"),
        Some(json!({ "from": keep_id })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, c) = call(
        &app,
        Method::POST,
        &format!("/customers/{keep_id}/merge"),
        Some(json!({ "from": gone_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    assert_eq!(c["name"], "Sam Lee");
    assert_eq!(c["email"], "sam@example.com");
    assert_eq!(c["phone"], "555-0142");
    assert_eq!(c["notes"], "Likes blue\n\nPays by Venmo");
    assert_eq!(c["order_count"], 1);
    let labels: Vec<_> = c["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["label"].clone())
        .collect();
    assert_eq!(labels, vec![json!("Home"), json!("Work")]);
    // The kept one's defaults stay.
    assert_eq!(c["addresses"][0]["ships_default"], true);
    assert_eq!(c["addresses"][1]["ships_default"], false);
    let (_, o) = call(&app, Method::GET, &format!("/orders/{order}"), None).await;
    assert_eq!(o["customer_id"], keep_id.as_str());
    assert_eq!(o["address_id"], work.as_str());
    let (status, _) = call(&app, Method::GET, &format!("/customers/{gone_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Gone, they can't be merged again.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/customers/{keep_id}/merge"),
        Some(json!({ "from": gone_id })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Erasing a customer: who they are goes, from them, their orders' copied
/// details and the history, and their orders stay for the totals. One
/// with no orders is simply gone.
#[tokio::test]
async fn a_customer_is_erased() {
    let app = app(test_db().await).await;
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Sam Quill", "email": "sam@example.com", "phone": "555-0142",
            "notes": "Likes blue", "tags": ["school"],
            "addresses": [{ "label": "Home", "line1": "1 Main St", "city": "Springfield" }]
        })),
    )
    .await;
    let id = sam["id"].as_str().unwrap().to_string();
    let address = sam["addresses"][0]["id"].clone();
    let (_, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({
            "customer_id": id, "address_id": address,
            "items": [{ "description": "Sign", "unit_price": 30 }]
        })),
    )
    .await;
    let oid = order["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::POST,
        &format!("/orders/{oid}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    // A change of email after it was copied: the history holds both.
    call(
        &app,
        Method::PUT,
        &format!("/customers/{id}"),
        Some(json!({ "name": "Sam Quill", "email": "quill@example.com" })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/orders/{oid}/customer-details"),
        None,
    )
    .await;

    let (_, before) = call(&app, Method::GET, &format!("/orders/{oid}/history"), None).await;
    assert!(before.to_string().contains("sam@example.com"), "{before}");
    let (status, erased) = call(&app, Method::POST, &format!("/customers/{id}/erase"), None).await;
    assert_eq!(status, StatusCode::OK, "{erased}");
    assert_eq!(erased["name"], "Erased customer");
    for gone in ["email", "phone", "notes", "company"] {
        assert_eq!(erased[gone], Value::Null, "{gone}");
    }
    assert_eq!(erased["addresses"], json!([]));
    assert_eq!(erased["tags"], json!([]));
    assert!(erased["archived_at"].is_string());
    assert_eq!(erased["order_count"], 1);

    let (_, order) = call(&app, Method::GET, &format!("/orders/{oid}"), None).await;
    assert_eq!(order["customer_name"], "Erased customer");
    assert_eq!(order["customer_details"]["email"], Value::Null);
    assert_eq!(order["customer_details"]["address"], Value::Null);
    assert_eq!(order["total"], json!(30.0));
    let (_, h) = call(&app, Method::GET, &format!("/orders/{oid}/history"), None).await;
    let (_, ch) = call(&app, Method::GET, &format!("/customers/{id}/history"), None).await;
    for text in [h.to_string(), ch.to_string(), order.to_string()] {
        for word in [
            "Sam",
            "Quill",
            "example.com",
            // The whole number: "555" alone turns up in ids and times.
            "555-0142",
            "Main St",
            "Springfield",
        ] {
            assert!(!text.contains(word), "{word} left in {text}");
        }
    }
    assert_eq!(ch[0]["action"], "erased");

    let (_, kim) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Kim" })),
    )
    .await;
    let kim = kim["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, Method::POST, &format!("/customers/{kim}/erase"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::GET, &format!("/customers/{kim}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Everything kept about a customer, in one file to give them: who they
/// are, their orders in full, and what happened to them.
#[tokio::test]
async fn a_customer_s_data_comes_out_in_one_file() {
    let app = app(test_db().await).await;
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Sam", "email": "sam@example.com", "tags": ["school"] })),
    )
    .await;
    let id = sam["id"].as_str().unwrap().to_string();
    let (_, order) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": id, "items": [{ "description": "Sign", "unit_price": 30 }] })),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Robin" })),
    )
    .await;
    let req = Request::builder()
        .uri(format!("/customers/{id}/export"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let disposition = resp.headers()[axum::http::header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        disposition.starts_with("attachment; filename=\"rollcall-customer-sam-"),
        "{disposition}"
    );
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let data: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(data["customer"]["email"], "sam@example.com");
    assert_eq!(data["customer"]["tags"], json!(["school"]));
    assert_eq!(data["orders"].as_array().unwrap().len(), 1);
    assert_eq!(data["orders"][0]["id"], order["id"]);
    assert_eq!(data["orders"][0]["items"][0]["description"], "Sign");
    assert_eq!(data["history"][0]["action"], "created");
    assert!(data["exported_at"].is_string());
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/customers/{}/export", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Tags of your own on a customer: trimmed, each once whatever its case,
/// kept by a PUT that leaves them out, and brought along by a merge.
#[tokio::test]
async fn a_customer_has_tags() {
    let app = app(test_db().await).await;
    let (status, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Sam", "tags": [" Wholesale ", "school", "wholesale", ""] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sam}");
    assert_eq!(sam["tags"], json!(["school", "Wholesale"]));
    let id = sam["id"].as_str().unwrap().to_string();
    let (_, kept) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}"),
        Some(json!({ "name": "Sam Lee" })),
    )
    .await;
    assert_eq!(kept["tags"], json!(["school", "Wholesale"]));
    let (_, list) = call(&app, Method::GET, "/customers", None).await;
    assert_eq!(list[0]["tags"], json!(["school", "Wholesale"]));
    for bad in [
        json!(["x".repeat(41)]),
        json!((0..21).map(|n| format!("t{n}")).collect::<Vec<_>>()),
    ] {
        let (status, _) = call(
            &app,
            Method::PUT,
            &format!("/customers/{id}"),
            Some(json!({ "name": "Sam Lee", "tags": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (_, other) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Samuel", "tags": ["SCHOOL", "local"] })),
    )
    .await;
    let (_, merged) = call(
        &app,
        Method::POST,
        &format!("/customers/{id}/merge"),
        Some(json!({ "from": other["id"] })),
    )
    .await;
    assert_eq!(merged["tags"], json!(["local", "school", "Wholesale"]));
    let (_, cleared) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}"),
        Some(json!({ "name": "Sam Lee", "tags": [] })),
    )
    .await;
    assert_eq!(cleared["tags"], json!([]));
}

/// A customer's history: what happened to their orders and to them (such
/// as a merge), newest first, each change saying which order it was.
#[tokio::test]
async fn a_customer_has_a_history() {
    let app = app(test_db().await).await;
    let add = |name: &'static str| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                "/customers",
                Some(json!({ "name": name })),
            )
            .await
            .1["id"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let sam = add("Sam").await;
    let other = add("Samuel").await;
    let robin = add("Robin").await;
    let order = |c: String| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                "/orders",
                Some(json!({ "customer_id": c, "items": [{ "description": "Sign", "unit_price": 30 }] })),
            )
            .await
            .1["id"]
            .as_str()
            .unwrap()
            .to_string()
        }
    };
    let mine = order(sam.clone()).await;
    let theirs = order(other.clone()).await;
    order(robin.clone()).await;
    call(
        &app,
        Method::POST,
        &format!("/orders/{mine}/status"),
        Some(json!({ "status": "confirmed" })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/customers/{sam}/merge"),
        Some(json!({ "from": other })),
    )
    .await;
    let (status, h) = call(
        &app,
        Method::GET,
        &format!("/customers/{sam}/history"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{h}");
    let h = h.as_array().unwrap();
    let seen: Vec<_> = h
        .iter()
        .map(|e| {
            (
                e["entity"].as_str().unwrap(),
                e["action"].as_str().unwrap(),
                e["order_id"].clone(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            ("customer", "merged", Value::Null),
            ("order", "status", json!(mine)),
            ("order", "created", json!(theirs)),
            ("order", "created", json!(mine)),
        ]
    );
    assert_eq!(h[0]["changes"]["from"], "Samuel");
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/customers/{}/history", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Two customers said not to be the same aren't offered as each other's
/// duplicates again, either way round.
#[tokio::test]
async fn customers_said_not_to_be_the_same_stay_apart() {
    let app = app(test_db().await).await;
    let add = |name: &'static str| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                "/customers",
                Some(json!({ "name": name, "phone": "555-014-2000" })),
            )
            .await
            .1["id"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let sam = add("Sam Lee").await;
    let jo = add("Jo Park").await;
    let matches = |except: String| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::GET,
                &format!("/customers/matches?phone=5550142000&except={except}"),
                None,
            )
            .await
            .1
            .as_array()
            .unwrap()
            .len()
        }
    };
    assert_eq!(matches(sam.clone()).await, 1);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/customers/{jo}/not-same"),
        Some(json!({ "other": sam })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(matches(sam.clone()).await, 0);
    assert_eq!(matches(jo.clone()).await, 0);
    // Said twice, it's still once.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/customers/{sam}/not-same"),
        Some(json!({ "other": jo })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// Customers who may be the one being added: the same email (in any case),
/// the same phone (only its digits count) or the same name. `except` leaves
/// one out, for a customer being changed.
#[tokio::test]
async fn customers_who_may_be_the_same_are_found() {
    let app = app(test_db().await).await;
    let add = |body: Value| {
        let app = app.clone();
        async move {
            call(&app, Method::POST, "/customers", Some(body)).await.1["id"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let sam =
        add(json!({ "name": "Sam Lee", "email": "Sam@Example.com", "phone": "(555) 014-2000" }))
            .await;
    let jo = add(json!({ "name": "Jo Park", "phone": "555-014-2000" })).await;
    add(json!({ "name": "Robin", "email": "robin@example.com" })).await;
    let found = |query: &'static str| {
        let app = app.clone();
        async move {
            let (status, v) = call(
                &app,
                Method::GET,
                &format!("/customers/matches?{query}"),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{v}");
            v.as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    (
                        m["customer"]["id"].as_str().unwrap().to_string(),
                        m["on"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        }
    };

    let m = found("email=%20sam@example.COM&phone=5550142000").await;
    assert_eq!(m.len(), 2, "{m:?}");
    assert_eq!(m[0], (sam.clone(), json!(["email", "phone"])));
    assert_eq!(m[1], (jo.clone(), json!(["phone"])));
    assert_eq!(
        found("name=%20sam%20LEE").await,
        vec![(sam.clone(), json!(["name"]))]
    );
    // Too few digits to tell anyone apart, and nothing asked: no one.
    assert!(found("phone=2000").await.is_empty());
    assert!(found("").await.is_empty());
    // Leaving out the one being changed.
    assert_eq!(
        found(Box::leak(
            format!("phone=5550142000&except={sam}").into_boxed_str()
        ))
        .await,
        vec![(jo, json!(["phone"]))]
    );
}

/// A new customer can come with their addresses, saved with them in one go:
/// if one address is wrong, nothing is saved.
#[tokio::test]
async fn a_customer_is_added_with_an_address() {
    let app = app(test_db().await).await;
    let (status, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Robin",
            "addresses": [{ "label": "Home", "line1": "4 High St", "city": "Springfield" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    assert_eq!(c["addresses"][0]["label"], "Home");
    assert_eq!(c["addresses"][0]["line1"], "4 High St");

    let (status, _) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "Kim",
            "addresses": [
                { "label": "Home", "line1": "1 Road" },
                { "label": "Work", "line1": " " }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, all) = call(&app, Method::GET, "/customers", None).await;
    assert!(all.as_array().unwrap().iter().all(|c| c["name"] != "Kim"));

    // Changing a customer leaves their addresses alone, whatever is sent.
    let id = c["id"].as_str().unwrap();
    let (status, c) = call(
        &app,
        Method::PUT,
        &format!("/customers/{id}"),
        Some(json!({ "name": "Robin Hale", "addresses": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(c["addresses"].as_array().unwrap().len(), 1);
}

/// What a customer owes is what is left to pay on their orders, each order
/// on its own, so one overpaid order doesn't hide another that is owed.
/// Quotes and cancelled orders owe nothing; refunds and voided payments
/// count as they do on the order.
#[tokio::test]
async fn a_customer_shows_what_they_owe() {
    let app = app(test_db().await).await;
    let (_, c) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Pat" })),
    )
    .await;
    let customer = c["id"].as_str().unwrap().to_string();
    let mut ids = vec![];
    for (status, price, on) in [
        ("confirmed", 30, "2026-11-02"),
        ("shipped", 20, "2026-12-20"),
        ("completed", 10, "2026-10-01"),
        ("quote", 99, "2026-12-27"),
        ("cancelled", 50, "2026-12-26"),
    ] {
        let (st, o) = call(
            &app,
            Method::POST,
            "/orders",
            Some(json!({
                "customer_id": customer, "status": status, "ordered_on": on,
                "items": [{ "description": "Vase", "unit_price": price }]
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        ids.push(o["id"].as_str().unwrap().to_string());
    }
    // #1: 30 owed, 10 paid. #2: overpaid by 5. #3: paid, then 4 refunded.
    // The quote has a deposit, which owes nothing yet.
    for (i, body) in [
        (0, json!({ "amount": 10 })),
        (1, json!({ "amount": 25 })),
        (2, json!({ "amount": 10 })),
        (2, json!({ "kind": "refund", "amount": 4 })),
        (3, json!({ "amount": 20 })),
    ] {
        let (st, _) = call(
            &app,
            Method::POST,
            &format!("/orders/{}/payments", ids[i]),
            Some(body),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    let (_, c) = call(&app, Method::GET, &format!("/customers/{customer}"), None).await;
    assert_eq!(c["spent"]["USD"], 60.0);
    assert_eq!(c["paid"]["USD"], 41.0);
    assert_eq!(c["owed"]["USD"], 24.0);
    // Confirmed is being worked on; shipped, completed, quotes and
    // cancelled are not.
    assert_eq!(c["open_orders"], 1);
    assert_eq!(c["last_ordered_on"], "2026-12-20");
    let (_, all) = call(&app, Method::GET, "/customers", None).await;
    let pat = &all.as_array().unwrap()[0];
    assert_eq!(pat["owed"], c["owed"]);
    assert_eq!(pat["paid"], c["paid"]);
    assert_eq!(pat["open_orders"], 1);
    assert_eq!(pat["last_ordered_on"], "2026-12-20");

    // Someone with no orders owes nothing and has no last order.
    let (_, lee) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Lee" })),
    )
    .await;
    assert_eq!(lee["owed"], json!({}));
    assert_eq!(lee["open_orders"], 0);
    assert!(lee["last_ordered_on"].is_null());
}

/// Each invoice or quote PDF downloaded or emailed is kept on the order, so
/// what the customer was given can be found again; only its own shop sees
/// it.
#[tokio::test]
async fn an_invoice_given_out_is_kept() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [{ "description": "Vase", "unit_price": 12 }] })),
    )
    .await;
    let id = o["id"].as_str().unwrap().to_string();
    let pdf = json!({ "pdf": "JVBERi0xLjQKJSVFT0YK" });
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/documents"),
        Some(json!({ "pdf": "PGh0bWw+" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/orders/{id}/documents"),
        Some(pdf.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, doc) = call(
        &app,
        Method::POST,
        &format!("/orders/{id}/documents"),
        Some(pdf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    assert_eq!(doc["kind"], "invoice");
    assert_eq!(doc["number"], o["number"]);
    assert_eq!(doc["sent_to"], Value::Null);
    assert_eq!(doc["actor_name"], "alice");
    assert_eq!(doc["size"], 15);

    let (_, docs) = call(&app, Method::GET, &format!("/orders/{id}/documents"), None).await;
    assert_eq!(docs.as_array().unwrap().len(), 1);
    let doc_id = doc["id"].as_str().unwrap();
    let (status, headers, bytes) =
        get_bytes(&app, &format!("/orders/{id}/documents/{doc_id}/file")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
    assert!(bytes.starts_with(b"%PDF-"));
    let (status, _, _) = get_bytes(&bob, &format!("/orders/{id}/documents/{doc_id}/file")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&bob, Method::GET, &format!("/orders/{id}/documents"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, h) = call(&app, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["action"], "downloaded");
    assert_eq!(h[0]["entity"], "document");
}

#[tokio::test]
async fn a_quote_says_how_long_it_holds() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let item = json!([{ "description": "Gear", "quantity": 1, "unit_price": 5 }]);
    let ok = |method: Method, path: String, body: Value| {
        let app = app.clone();
        async move {
            let (status, o) = call(&app, method, &path, Some(body)).await;
            assert!(status.is_success(), "{o}");
            o
        }
    };
    let o = ok(
        Method::POST,
        "/orders".into(),
        json!({ "items": item, "valid_until": "2027-01-31" }),
    )
    .await;
    assert_eq!(o["status"], "quote");
    assert_eq!(o["valid_until"], "2027-01-31");
    let at = format!("/orders/{}", o["id"].as_str().unwrap());

    // Left out by an app that doesn't know it, it stays.
    let o = ok(Method::PUT, at.clone(), json!({ "items": item })).await;
    assert_eq!(o["valid_until"], "2027-01-31");
    let o = ok(
        Method::PUT,
        at.clone(),
        json!({ "items": item, "valid_until": "2020-01-05" }),
    )
    .await;
    assert_eq!(o["valid_until"], "2020-01-05");
    let (_, h) = call(&app, Method::GET, &format!("{at}/history"), None).await;
    assert_eq!(
        h[0]["changes"]["valid_until"],
        json!(["2027-01-31", "2020-01-05"])
    );

    // A copy is a new quote, with no date yet.
    let copy = ok(Method::POST, format!("{at}/duplicate"), json!({})).await;
    assert_eq!(copy["valid_until"], Value::Null);

    // Past its day, it can still be confirmed.
    let o = ok(
        Method::POST,
        format!("{at}/status"),
        json!({ "status": "confirmed" }),
    )
    .await;
    assert_eq!(o["status"], "confirmed");
    let o = ok(
        Method::PUT,
        at,
        json!({ "items": item, "valid_until": null }),
    )
    .await;
    assert_eq!(o["valid_until"], Value::Null);
}
