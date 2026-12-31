//! A shop shared with other logins: staff work its orders, customers and
//! payments, viewers only look, and only the owner changes its settings or
//! who is in it. Everything they do names who did it.

use super::*;

#[tokio::test]
async fn a_shop_is_shared_with_staff_and_viewers() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (sam, sam_id) = as_user(&pool, "sam").await;
    let (val, _) = as_user(&pool, "val").await;
    let (bob, _) = as_user(&pool, "bob").await;
    call(
        &alice,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;

    // On their own, each works in their own shop.
    let (_, mine) = call(&sam, Method::GET, "/orders/shop", None).await;
    assert_eq!(mine["role"], "owner");
    assert_eq!(mine["owner_name"], "sam");

    // Only the owner says who is in the shop, and only someone who
    // accepts is in it.
    let add = |who: &str, role: &str| json!({ "username": who, "role": role });
    let (status, _) = call(
        &sam,
        Method::POST,
        "/orders/invites",
        Some(add("val", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "sam's own shop");
    accept(&val, &sam).await;
    let (status, _) = call(
        &sam,
        Method::DELETE,
        &format!("/orders/members/{}", {
            let (_, m) = call(&sam, Method::GET, "/orders/members", None).await;
            m[0]["user_id"].as_str().unwrap().to_string()
        }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for (body, want) in [
        (add("nobody", "staff"), StatusCode::NOT_FOUND),
        (add("alice", "staff"), StatusCode::BAD_REQUEST),
        (add("sam", "boss"), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let (status, e) = call(&alice, Method::POST, "/orders/invites", Some(body)).await;
        assert_eq!(status, want, "{e}");
    }
    let (status, m) = call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(add("sam", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{m}");
    assert_eq!(m["username"], "sam");
    assert_eq!(m["role"], "staff");
    accept(&sam, &alice).await;
    let (status, _) = call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(add("val", "viewer")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    accept(&val, &alice).await;
    // One shop per login.
    let (status, _) = call(
        &bob,
        Method::POST,
        "/orders/invites",
        Some(add("sam", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "an invite waits");
    let (status, _) = call(&sam, Method::POST, &accept_path(&bob).await, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, members) = call(&alice, Method::GET, "/orders/members", None).await;
    assert_eq!(members.as_array().unwrap().len(), 2);
    for who in [&sam, &val] {
        let (status, _) = call(who, Method::GET, "/orders/members", None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    // Staff work in the owner's shop.
    let (_, shop) = call(&sam, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "staff");
    assert_eq!(shop["owner_name"], "alice");
    let (_, s) = call(&sam, Method::GET, "/orders/settings", None).await;
    assert_eq!(s["enabled"], true);
    let (status, c) = call(
        &sam,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Pat" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    let (status, o) = call(
        &sam,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": c["id"], "items": [{ "description": "Vase", "unit_price": 12 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let id = o["id"].as_str().unwrap().to_string();
    let (status, paid) = call(
        &sam,
        Method::POST,
        &format!("/orders/{id}/payments"),
        Some(json!({ "amount": 12, "method": "Cash" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{paid}");
    let (_, theirs) = call(&alice, Method::GET, "/orders", None).await;
    assert_eq!(theirs.as_array().unwrap().len(), 1);
    let (_, customers) = call(&alice, Method::GET, "/customers", None).await;
    assert_eq!(customers[0]["name"], "Pat");
    let (_, h) = call(&alice, Method::GET, &format!("/orders/{id}/history"), None).await;
    assert_eq!(h[0]["actor_name"], "sam");
    assert_eq!(h[0]["actor_id"], sam_id.as_str());
    let (status, product) = call(
        &sam,
        Method::POST,
        "/products",
        Some(json!({ "name": "Vase", "options": [{ "price": 12 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    let product = format!("/products/{}", product["id"].as_str().unwrap());
    // But not its settings, payment methods or Etsy.
    for (method, path, body) in [
        (Method::PUT, "/orders/settings", json!({ "enabled": false })),
        (
            Method::PUT,
            "/orders/invoice",
            json!({ "business_name": "Sam's" }),
        ),
        (Method::PUT, "/orders/email", json!({ "subject": "Hi" })),
        (Method::POST, "/payment-methods", json!({ "name": "Venmo" })),
        (Method::PUT, "/orders/costs", json!({ "labor_per_hour": 1 })),
        (Method::DELETE, "/orders/etsy", json!(null)),
    ] {
        let (status, e) = call(&sam, method, path, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {e}");
    }
    let (status, _) = call(&sam, Method::GET, "/payment-methods", None).await;
    assert_eq!(status, StatusCode::OK);

    // Viewers only look.
    let (_, shop) = call(&val, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "viewer");
    let (_, seen) = call(&val, Method::GET, "/orders", None).await;
    assert_eq!(seen.as_array().unwrap().len(), 1);
    let (status, _) = call(&val, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&val, Method::GET, &product, None).await;
    assert_eq!(status, StatusCode::OK);
    let vase = json!({ "name": "Vase", "options": [{ "price": 1 }] });
    for (method, path, body) in [
        (Method::POST, "/products".to_string(), vase.clone()),
        (Method::PUT, product.clone(), vase),
        (Method::DELETE, product.clone(), json!(null)),
        (Method::POST, format!("{product}/archive"), json!(null)),
        (Method::POST, "/orders".to_string(), json!({ "items": [] })),
        (
            Method::POST,
            format!("/orders/{id}/payments"),
            json!({ "amount": 1 }),
        ),
        (
            Method::POST,
            "/customers".to_string(),
            json!({ "name": "Kim" }),
        ),
        (Method::POST, format!("/orders/{id}/archive"), json!(null)),
        (
            Method::PUT,
            format!("/orders/{id}/costs"),
            json!({ "labor_minutes": 5 }),
        ),
        (
            Method::PUT,
            format!(
                "/orders/{id}/payments/{}/fee",
                paid["payments"][0]["id"].as_str().unwrap()
            ),
            json!({ "fee": 1 }),
        ),
    ] {
        let (status, e) = call(&val, method, &path, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {e}");
    }

    // Someone else's shop stays theirs.
    let (_, none) = call(&bob, Method::GET, "/orders", None).await;
    assert_eq!(none, json!([]));
    let (status, _) = call(&bob, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Taken out of the shop, sam is back in their own.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/orders/members/{sam_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, back) = call(&sam, Method::GET, "/orders", None).await;
    assert_eq!(back, json!([]));
    let (status, _) = call(&sam, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Where `who` accepts the invite from `owner`'s shop.
async fn accept_path(owner: &Router) -> String {
    let (_, shop) = call(owner, Method::GET, "/orders/shop", None).await;
    format!(
        "/orders/shop/invites/{}/accept",
        shop["owner_id"].as_str().unwrap()
    )
}

/// `who` accepts the invite from `owner`'s shop.
async fn accept(who: &Router, owner: &Router) {
    let (status, body) = call(who, Method::POST, &accept_path(owner).await, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
