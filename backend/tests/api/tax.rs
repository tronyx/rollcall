//! Tax: the shop's tax settings and its saved tax rates.

use super::*;

/// An amount in an answer, as a number.
fn amount(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_else(|| panic!("not an amount: {v}"))
}

fn austin() -> Value {
    json!({
        "name": "Austin, TX",
        "label": "Sales tax",
        "country": "us",
        "region": " TX ",
        "postal_prefixes": ["787", " 78701 ", "787"],
        "shipping_taxed": true,
        "checked_on": "2026-12-20",
        "parts": [
            { "name": "Texas", "rate": 6.25 },
            { "name": "City", "rate": 1 },
            { "name": "Transit", "rate": 1 }
        ]
    })
}

#[tokio::test]
async fn tax_is_off_until_it_is_turned_on() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, t) = call(&app, Method::GET, "/orders/tax", None).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert_eq!(
        t,
        json!({ "enabled": false, "country": null, "tax_id_label": null, "tax_id": null })
    );

    let body = json!({ "enabled": true, "country": "gb", "tax_id_label": " VAT number ",
                       "tax_id": "GB 123 4567 89" });
    let (status, t) = call(&app, Method::PUT, "/orders/tax", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert_eq!(
        t,
        json!({ "enabled": true, "country": "GB", "tax_id_label": "VAT number",
                "tax_id": "GB 123 4567 89" })
    );
    let (_, again) = call(&app, Method::GET, "/orders/tax", None).await;
    assert_eq!(again, t);

    for bad in [
        json!({ "enabled": true, "country": "GBR" }),
        json!({ "enabled": true, "country": "1A" }),
        json!({ "enabled": true, "tax_id": "x".repeat(41) }),
    ] {
        let (status, e) = call(&app, Method::PUT, "/orders/tax", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
}

#[tokio::test]
async fn a_tax_rate_is_kept_with_its_parts() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!((status, list), (StatusCode::OK, json!([])));

    let (status, r) = call(&app, Method::POST, "/orders/tax-rates", Some(austin())).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r["name"], "Austin, TX");
    assert_eq!(r["label"], "Sales tax");
    assert_eq!(r["country"], "US");
    assert_eq!(r["region"], "TX");
    assert_eq!(r["postal_prefixes"], json!(["787", "78701"]));
    assert_eq!(r["shipping_taxed"], true);
    assert_eq!(r["prices_include"], false);
    assert_eq!(r["round_each"], false);
    assert_eq!(r["is_home"], false);
    assert_eq!(r["checked_on"], "2026-12-20");
    assert!(r["archived_at"].is_null());
    assert_eq!(r["parts"].as_array().unwrap().len(), 3);
    assert_eq!(r["parts"][0]["name"], "Texas");
    assert_eq!(amount(&r["parts"][0]["rate"]), 6.25);
    assert_eq!(amount(&r["total"]), 8.25);

    // Changed: one part with six decimals, inside the prices.
    let id = r["id"].as_str().unwrap().to_string();
    let mut body = austin();
    body["name"] = json!("Quebec");
    body["prices_include"] = json!(true);
    body["round_each"] = json!(true);
    body["parts"] = json!([{ "name": "GST", "rate": 5 }, { "name": "QST", "rate": 9.975 }]);
    let (status, r) = call(
        &app,
        Method::PUT,
        &format!("/orders/tax-rates/{id}"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["name"], "Quebec");
    assert_eq!(
        (r["prices_include"].clone(), r["round_each"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(r["parts"].as_array().unwrap().len(), 2);
    assert_eq!(amount(&r["parts"][1]["rate"]), 9.975);
    assert_eq!(amount(&r["total"]), 14.975);

    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Quebec");

    // No day given on a change keeps the day it was last checked.
    let mut body = austin();
    body.as_object_mut().unwrap().remove("checked_on");
    let (_, r) = call(
        &app,
        Method::PUT,
        &format!("/orders/tax-rates/{id}"),
        Some(body),
    )
    .await;
    assert_eq!(r["checked_on"], "2026-12-20", "{r}");
}

#[tokio::test]
async fn a_tax_rate_must_make_sense() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let with = |key: &str, v: Value| {
        let mut b = austin();
        b[key] = v;
        b
    };
    for bad in [
        with("name", json!(" ")),
        with("label", json!("")),
        with("country", json!("Texas")),
        with("parts", json!([])),
        with(
            "parts",
            json!(vec![json!({ "name": "Part", "rate": 1 }); 9]),
        ),
        with("parts", json!([{ "name": "Too much", "rate": 100.5 }])),
        with("parts", json!([{ "name": "Below", "rate": -1 }])),
        with("parts", json!([{ "name": "Fine", "rate": 1.1234567 }])),
        with("parts", json!([{ "name": " ", "rate": 1 }])),
        with("postal_prefixes", json!(["78 7!"])),
    ] {
        let (status, e) = call(&app, Method::POST, "/orders/tax-rates", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn one_rate_is_for_pickup_at_home() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let mut home = austin();
    home["is_home"] = json!(true);
    let (_, a) = call(&app, Method::POST, "/orders/tax-rates", Some(home.clone())).await;
    home["name"] = json!("Round Rock, TX");
    let (_, b) = call(&app, Method::POST, "/orders/tax-rates", Some(home)).await;
    assert_eq!(b["is_home"], true);
    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    let home_of = |id: &Value| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id)
            .unwrap()["is_home"]
            .clone()
    };
    assert_eq!(home_of(&a["id"]), false);
    assert_eq!(home_of(&b["id"]), true);
}

#[tokio::test]
async fn a_tax_rate_is_archived_or_deleted() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, r) = call(&app, Method::POST, "/orders/tax-rates", Some(austin())).await;
    let id = r["id"].as_str().unwrap().to_string();

    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/orders/tax-rates/{id}/archive"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert!(r["archived_at"].is_string());
    // Still listed, so orders that used it can name it.
    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert!(list[0]["archived_at"].is_string());
    let (_, r) = call(
        &app,
        Method::POST,
        &format!("/orders/tax-rates/{id}/unarchive"),
        None,
    )
    .await;
    assert!(r["archived_at"].is_null(), "{r}");

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/orders/tax-rates/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list, json!([]));
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/orders/tax-rates/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_rate_an_order_has_used_is_archived_not_deleted() {
    use rollcall::db::q;
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, r) = call(&app, Method::POST, "/orders/tax-rates", Some(austin())).await;
    let id = r["id"].as_str().unwrap().to_string();
    let (_, o) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Dragon", "quantity": 1, "unit_price": 18 }] })),
    )
    .await;
    let oid: uuid::Uuid = o["id"].as_str().unwrap().parse().unwrap();
    let rid: uuid::Uuid = id.parse().unwrap();
    pool.run(
        q(
            "INSERT INTO order_tax (order_id, tax_rate_id, name, label, rate_source, \
           created_at, updated_at) VALUES ($1, $2, 'Austin, TX', 'Sales tax', 'saved', $3, $3)",
        )
        .bind(oid)
        .bind(rid)
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let (status, e) = call(
        &app,
        Method::DELETE,
        &format!("/orders/tax-rates/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    let (_, list) = call(&app, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn tax_is_set_by_the_shop_s_owner_and_seen_by_its_members() {
    let pool = test_db().await;
    let (owner, _) = as_user(&pool, "sam").await;
    let (staff, _) = as_user(&pool, "val").await;
    let (other, _) = as_user(&pool, "bob").await;
    call(
        &owner,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    let (_, r) = call(&owner, Method::POST, "/orders/tax-rates", Some(austin())).await;
    let id = r["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &owner,
        Method::POST,
        "/orders/invites",
        Some(json!({ "username": "val", "role": "staff" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, shop) = call(&owner, Method::GET, "/orders/shop", None).await;
    let accept = format!(
        "/orders/shop/invites/{}/accept",
        shop["owner_id"].as_str().unwrap()
    );
    let (status, body) = call(&staff, Method::POST, &accept, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Staff see the shop's rates, to work out an order's tax, but don't
    // change them or the shop's tax settings.
    let (_, list) = call(&staff, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list[0]["id"], id.as_str(), "{list}");
    let (status, _) = call(&staff, Method::GET, "/orders/tax", None).await;
    assert_eq!(status, StatusCode::OK);
    for (method, path, body) in [
        (
            Method::POST,
            "/orders/tax-rates".to_string(),
            Some(austin()),
        ),
        (
            Method::PUT,
            format!("/orders/tax-rates/{id}"),
            Some(austin()),
        ),
        (
            Method::POST,
            format!("/orders/tax-rates/{id}/archive"),
            None,
        ),
        (Method::DELETE, format!("/orders/tax-rates/{id}"), None),
        (
            Method::PUT,
            "/orders/tax".to_string(),
            Some(json!({ "enabled": true })),
        ),
    ] {
        let (status, e) = call(&staff, method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {e}");
    }

    // Another shop has none of them.
    let (_, list) = call(&other, Method::GET, "/orders/tax-rates", None).await;
    assert_eq!(list, json!([]));
    for (method, path, body) in [
        (
            Method::PUT,
            format!("/orders/tax-rates/{id}"),
            Some(austin()),
        ),
        (
            Method::POST,
            format!("/orders/tax-rates/{id}/archive"),
            None,
        ),
        (Method::DELETE, format!("/orders/tax-rates/{id}"), None),
    ] {
        let (status, _) = call(&other, method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
}
