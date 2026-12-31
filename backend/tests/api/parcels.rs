//! What orders are sent in: saved package sizes, each order's package and
//! weight, and the file of them for Pirate Ship.

use super::*;

async fn text(app: &Router, path: &str) -> (StatusCode, String) {
    let r = app
        .clone()
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = r.status();
    let b = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&b).into_owned())
}

async fn package(app: &Router, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, "/packages", Some(body)).await
}

fn small() -> Value {
    json!({ "name": "Small box", "length_in": 8, "width_in": 6.5, "height_in": 4, "weight_oz": 3.2 })
}

async fn order(app: &Router, customer: Value) -> Value {
    let (status, c) = call(app, Method::POST, "/customers", Some(customer)).await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    let (status, o) = call(
        app,
        Method::POST,
        "/orders",
        Some(
            json!({ "customer_id": c["id"], "address_id": c["addresses"][0]["id"],
                     "status": "ready",
                     "items": [{ "description": "Vase", "quantity": 2, "sku": "V-1" },
                               { "description": "Hook" }] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

fn dana() -> Value {
    json!({ "name": "Dana Reed", "email": "dana@example.com", "company": "Reed & Co.",
            "kind": "business",
            "addresses": [{ "label": "Shop", "line1": "1 Elm St", "line2": "Apt 5",
                            "city": "Boston", "region": "MA", "postal_code": "02139",
                            "country": "United States", "country_code": "US" }] })
}

#[tokio::test]
async fn package_sizes_are_kept_changed_and_deleted() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (status, p) = package(&app, small()).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["width_in"], 6.5);
    // A mailer is flat, and may weigh next to nothing.
    let (status, m) = package(
        &app,
        json!({ "name": "Mailer", "length_in": 9, "width_in": 6 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{m}");
    assert!(m["height_in"].is_null());
    assert_eq!(m["weight_oz"], 0.0);

    for bad in [
        json!({ "name": " ", "length_in": 9, "width_in": 6 }),
        json!({ "name": "A", "length_in": 0, "width_in": 6 }),
        json!({ "name": "A", "length_in": 9, "width_in": 6, "height_in": -1 }),
        json!({ "name": "A", "length_in": 9, "width_in": 6, "weight_oz": -1 }),
        json!({ "name": "A", "length_in": 5000, "width_in": 6 }),
    ] {
        assert_eq!(
            package(&app, bad.clone()).await.0,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }

    let one = format!("/packages/{}", p["id"].as_str().unwrap());
    let mut bigger = small();
    bigger["height_in"] = json!(5);
    assert_eq!(
        call(&bob, Method::PUT, &one, Some(bigger.clone())).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, p) = call(&app, Method::PUT, &one, Some(bigger)).await;
    assert_eq!(p["height_in"], 5.0);
    assert_eq!(
        call(&bob, Method::DELETE, &one, None).await.0,
        StatusCode::NOT_FOUND
    );
    // By name.
    let (_, all) = call(&app, Method::GET, "/packages", None).await;
    let names: Vec<_> = all.as_array().unwrap().iter().map(|p| &p["name"]).collect();
    assert_eq!(names, ["Mailer", "Small box"]);
    let (_, theirs) = call(&bob, Method::GET, "/packages", None).await;
    assert!(theirs.as_array().unwrap().is_empty());
    assert_eq!(
        call(&app, Method::DELETE, &one, None).await.0,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn orders_are_packed_and_written_to_a_file_for_pirate_ship() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (_, p) = package(&app, small()).await;
    let o = order(&app, dana()).await;
    let gift = order(
        &app,
        json!({ "name": "Lee", "addresses": [{ "label": "Mum", "recipient": "=Ann", "line1": "2 Oak",
                "city": "Leeds", "postal_code": "LS1", "country": "United Kingdom",
                "country_code": "GB" }] }),
    )
    .await;
    let (status, said) = call(
        &app,
        Method::PUT,
        "/orders/parcels",
        Some(json!({ "parcels": [
            { "order_id": o["id"], "package_id": p["id"], "weight_oz": 20.5 },
            { "order_id": gift["id"] }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{said}");
    let id = o["id"].as_str().unwrap();
    let (_, saved) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(saved["package_id"], p["id"]);
    assert_eq!(saved["weight_oz"], 20.5);
    // Someone with the order open can still save it.
    assert_eq!(saved["version"], o["version"]);

    let file = format!(
        "/orders/pirate-ship.csv?ids={},{}",
        gift["id"].as_str().unwrap(),
        id
    );
    let (status, csv) = text(&app, &file).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "Order ID,Name,Company,Address,Address Line 2,City,State,ZIP,Country,Email,Weight (oz),\
         Length (in),Width (in),Height (in),Items"
    );
    let n = |o: &Value| o["number"].as_i64().unwrap();
    // By order number, whichever way they were asked for.
    assert_eq!(
        lines[1],
        format!(
            "{},Dana Reed,Reed & Co.,1 Elm St,Apt 5,Boston,MA,02139,US,dana@example.com,20.5,\
             8,6.5,4,2 x Vase (V-1); Hook",
            n(&o)
        )
    );
    // To someone else, with no package or weight yet; nothing runs as a
    // formula.
    assert_eq!(
        lines[2],
        format!(
            "{},'=Ann,,2 Oak,,Leeds,,LS1,GB,,,,,,2 x Vase (V-1); Hook",
            n(&gift)
        )
    );

    // Deleting the package leaves the order's weight.
    call(
        &app,
        Method::DELETE,
        &format!("/packages/{}", p["id"].as_str().unwrap()),
        None,
    )
    .await;
    let (_, saved) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert!(saved["package_id"].is_null());
    assert_eq!(saved["weight_oz"], 20.5);
}

#[tokio::test]
async fn a_parcel_is_refused_whole_when_one_is_wrong() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let o = order(&app, dana()).await;
    let theirs = order(&bob, dana()).await;
    let (_, box_) = package(&bob, small()).await;
    let good = json!({ "order_id": o["id"], "weight_oz": 5 });
    for bad in [
        json!({ "order_id": theirs["id"], "weight_oz": 5 }),
        json!({ "order_id": o["id"], "package_id": box_["id"] }),
        json!({ "order_id": o["id"], "weight_oz": 0 }),
        json!({ "order_id": o["id"], "weight_oz": 100000 }),
    ] {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/orders/parcels",
            Some(json!({ "parcels": [good, bad] })),
        )
        .await;
        assert!(status.is_client_error(), "{bad}");
    }
    let id = o["id"].as_str().unwrap();
    let (_, saved) = call(&app, Method::GET, &format!("/orders/{id}"), None).await;
    assert!(saved["weight_oz"].is_null());

    // Another shop's order, one with no address, and none at all.
    let file = |ids: &str| format!("/orders/pirate-ship.csv?ids={ids}");
    let other = theirs["id"].as_str().unwrap();
    assert_eq!(text(&app, &file(other)).await.0, StatusCode::NOT_FOUND);
    let (_, bare) = call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Vase" }] })),
    )
    .await;
    let (status, said) = text(&app, &file(bare["id"].as_str().unwrap())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(said.contains("no address"), "{said}");
    assert_eq!(text(&app, &file("")).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_product_keeps_what_a_piece_weighs() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let body = |oz: Value| json!({ "name": "Vase", "weight_oz": oz, "options": [{ "price": 9 }] });
    let (status, p) = call(&app, Method::POST, "/products", Some(body(json!(6.25)))).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["weight_oz"], 6.25);
    let one = format!("/products/{}", p["id"].as_str().unwrap());
    let (_, p) = call(&app, Method::PUT, &one, Some(body(json!(null)))).await;
    assert!(p["weight_oz"].is_null());
    let (status, _) = call(&app, Method::PUT, &one, Some(body(json!(-1)))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
