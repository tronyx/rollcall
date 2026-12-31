//! What's left over of a print, kept as stock and taken by later orders.

use super::*;

/// A shop with a product of 6 to a plate, and a finished print of it that
/// took 60 g at $20 a kilo.
struct Shop {
    app: Router,
    product: Value,
    print: Value,
}

async fn shop() -> Shop {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let mut s = new_spool("Black", "#101010", 1000.0);
    s["price"] = json!(20);
    s["currency"] = json!("USD");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(s)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let (_, model) = post_files(
        &app,
        "/models",
        &[("name", "Dragon")],
        &[("a.stl", b"solid a\nendsolid a\n")],
    )
    .await;
    let (status, product) = call(
        &app,
        Method::POST,
        "/products",
        Some(json!({ "name": "Dragon", "model_id": model["id"], "pieces_per_plate": 6,
                     "options": [{ "name": "Black", "price": 12 }, { "name": "Red", "price": 12 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{product}");
    call(
        &app,
        Method::POST,
        &format!("/spools/{}/weight", spool["id"].as_str().unwrap()),
        Some(json!({ "kind": "print", "delta_g": -60, "print_name": "Dragons" })),
    )
    .await;
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    Shop {
        app,
        product,
        print: prints[0]["id"].clone(),
    }
}

impl Shop {
    /// An order of so many, and the path of its item.
    async fn order(&self, quantity: i32) -> (Value, String) {
        let (status, o) = call(
            &self.app,
            Method::POST,
            "/orders",
            Some(json!({ "status": "confirmed", "items": [
                { "description": "Dragon", "quantity": quantity, "unit_price": 12,
                  "model_id": self.product["model_id"],
                  "product_option_id": self.product["options"][0]["id"] }
            ] })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{o}");
        let path = format!(
            "/orders/{}/items/{}",
            o["id"].as_str().unwrap(),
            o["items"][0]["id"].as_str().unwrap()
        );
        (o, path)
    }

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, v) = call(&self.app, method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {v}");
        v
    }

    /// Counts the print toward an item, and keeps the rest of it.
    async fn count(&self, item: &str, pieces: i32) -> Value {
        self.ok(
            Method::POST,
            &format!("{item}/prints"),
            Some(json!({ "print_id": self.print, "pieces": pieces })),
        )
        .await
    }

    fn keep(&self, item: &str) -> String {
        format!("{item}/prints/{}/stock", self.print.as_str().unwrap())
    }

    async fn stock(&self) -> [i64; 2] {
        let path = format!("/products/{}", self.product["id"].as_str().unwrap());
        let p = self.ok(Method::GET, &path, None).await;
        [0, 1].map(|n| p["options"][n]["stock"].as_i64().unwrap())
    }

    async fn set(&self, option: usize, pieces: i32) -> (StatusCode, Value) {
        let path = format!(
            "/products/{}/options/{}/stock",
            self.product["id"].as_str().unwrap(),
            self.product["options"][option]["id"].as_str().unwrap()
        );
        call(
            &self.app,
            Method::PUT,
            &path,
            Some(json!({ "pieces": pieces })),
        )
        .await
    }
}

#[tokio::test]
async fn leftovers_are_kept_and_pay_their_share_later() {
    let shop = shop().await;
    let (_, first) = shop.order(2).await;
    let o = shop.count(&first, 2).await;
    assert_eq!(o["items"][0]["prints"][0]["left_over"], 4, "{o}");
    let o = shop.ok(Method::POST, &shop.keep(&first), None).await;
    assert_eq!(o["items"][0]["prints"][0]["left_over"], 0);
    assert_eq!(o["items"][0]["in_stock"], 4);
    // The print made 6, so two of them are a third of its $1.20.
    assert_eq!(o["cost"], 0.4, "{o}");
    assert_eq!(shop.stock().await, [4, 0]);
    // Once only.
    let (status, _) = call(&shop.app, Method::POST, &shop.keep(&first), None).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // The next order takes three, and pays for three.
    let (o, second) = shop.order(3).await;
    assert_eq!(o["items"][0]["in_stock"], 4);
    let take = format!("{second}/stock");
    let (status, _) = call(&shop.app, Method::POST, &take, Some(json!({ "pieces": 4 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let o = shop
        .ok(Method::POST, &take, Some(json!({ "pieces": 3 })))
        .await;
    let item = &o["items"][0];
    assert_eq!(item["printed"], 3, "{o}");
    assert_eq!(item["from_stock"], 3);
    assert_eq!(item["in_stock"], 1);
    assert_eq!(item["prints"][0]["print_id"], shop.print);
    assert_eq!(item["prints"][0]["left_over"], 0);
    assert_eq!(o["cost"], 0.6);

    // Put back, all of it.
    let o = shop.ok(Method::DELETE, &take, None).await;
    assert_eq!(o["items"][0]["printed"], 0);
    assert_eq!(o["items"][0]["prints"], json!([]));
    assert_eq!(shop.stock().await, [4, 0]);
    let (status, _) = call(&shop.app, Method::DELETE, &take, None).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, history) = call(
        &shop.app,
        Method::GET,
        &format!("/orders/{}/history", o["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(history[0]["action"], "stock_returned");
    assert_eq!(history[1]["action"], "stock_used");
    assert_eq!(history[1]["changes"]["pieces"], json!([null, 3]));
}

#[tokio::test]
async fn stock_goes_back_when_its_order_lets_go() {
    let shop = shop().await;
    let (_, first) = shop.order(2).await;
    shop.count(&first, 2).await;
    shop.ok(Method::POST, &shop.keep(&first), None).await;

    // Unlinking the print it came from.
    let (_, item) = shop.order(3).await;
    let take = format!("{item}/stock");
    let three = Some(json!({ "pieces": 3 }));
    shop.ok(Method::POST, &take, three.clone()).await;
    let print = shop.print.as_str().unwrap();
    let o = shop
        .ok(Method::DELETE, &format!("{item}/prints/{print}"), None)
        .await;
    assert_eq!(o["items"][0]["from_stock"], 0);
    assert_eq!(shop.stock().await, [4, 0]);

    // Removing the item.
    shop.ok(Method::POST, &take, three).await;
    assert_eq!(shop.stock().await, [1, 0]);
    let path = format!("/orders/{}", o["id"].as_str().unwrap());
    shop.ok(
        Method::PUT,
        &path,
        Some(json!({ "status": "confirmed", "items": [{ "description": "Other" }] })),
    )
    .await;
    assert_eq!(shop.stock().await, [4, 0]);
}

#[tokio::test]
async fn stock_is_corrected_by_hand() {
    let shop = shop().await;
    let (_, first) = shop.order(2).await;
    shop.count(&first, 2).await;
    shop.ok(Method::POST, &shop.keep(&first), None).await;
    // One broke: it isn't offered as left over again.
    let (status, p) = shop.set(0, 3).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["options"][0]["stock"], 3);
    let id = first.split('/').nth(2).unwrap();
    let o = shop.ok(Method::GET, &format!("/orders/{id}"), None).await;
    assert_eq!(o["items"][0]["prints"][0]["left_over"], 0);
    assert_eq!(o["cost"], 0.4);

    // Five more than Rollcall knew of, which have no print.
    shop.set(0, 8).await;
    let (_, item) = shop.order(5).await;
    let take = format!("{item}/stock");
    let o = shop
        .ok(Method::POST, &take, Some(json!({ "pieces": 5 })))
        .await;
    assert_eq!(o["items"][0]["printed"], 5);
    assert_eq!(o["items"][0]["printed_by_hand"], 2);
    // Marking fewer printed by hand gives those back.
    let o = shop
        .ok(
            Method::PUT,
            &format!("{item}/printed"),
            Some(json!({ "pieces": 0 })),
        )
        .await;
    assert_eq!(o["items"][0]["from_stock"], 3);
    assert_eq!(shop.stock().await, [5, 0]);

    // An option with stock stays until it's set to 0.
    shop.set(1, 2).await;
    let path = format!("/products/{}", shop.product["id"].as_str().unwrap());
    let one = json!({ "name": "Dragon", "options": [
        { "id": shop.product["options"][0]["id"], "name": "Black", "price": 12 }
    ] });
    let (status, _) = call(&shop.app, Method::PUT, &path, Some(one.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT);
    shop.set(1, 0).await;
    shop.ok(Method::PUT, &path, Some(one)).await;
    let (status, _) = shop.set(1, 1).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = shop.set(0, -1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
