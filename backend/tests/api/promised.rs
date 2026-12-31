//! The filament open orders still need, on the order and the reorder list.

use super::*;

/// A shop with 100 g of black, and a model of one plate taking 40 g.
struct Shop {
    app: Router,
    black: Value,
    model: Value,
}

async fn shop() -> Shop {
    let mut st = state(test_db().await);
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    call(
        &app,
        Method::PUT,
        "/reorder/settings",
        Some(json!({ "days_ahead": 0 })),
    )
    .await;
    let (status, _) = call(
        &app,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#101010", 100.0)),
    )
    .await;
    let gcode = orca_gcode(&[("Bambu PLA Basic", "40")]);
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
    ]);
    let (_, m) = post_files(&app, "/models", &[], &[("Clip.gcode.3mf", &threemf)]).await;
    Shop {
        app,
        black: spool["filament_id"].clone(),
        model: m["id"].clone(),
    }
}

impl Shop {
    async fn order(&self, status: &str, quantity: i32) -> Value {
        let (code, o) = call(
            &self.app,
            Method::POST,
            "/orders",
            Some(json!({ "status": status, "items": [
                { "description": "Clip", "quantity": quantity, "model_id": self.model,
                  "filament_id": self.black }
            ] })),
        )
        .await;
        assert_eq!(code, StatusCode::CREATED, "{o}");
        o
    }

    async fn needs(&self, o: &Value) -> Value {
        let path = format!("/orders/{}/filament", o["id"].as_str().unwrap());
        let (status, n) = call(&self.app, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK, "{n}");
        n
    }

    async fn reorder(&self) -> Value {
        call(&self.app, Method::GET, "/reorder", None).await.1
    }
}

fn grams(n: &Value) -> [f64; 4] {
    let f = &n["filaments"][0];
    ["needed_g", "on_hand_g", "other_orders_g", "short_g"]
        .map(|k| f[k].as_f64().unwrap_or_else(|| panic!("no {k} in {n}")))
}

#[tokio::test]
async fn an_order_says_what_filament_it_needs() {
    let shop = shop().await;
    let first = shop.order("confirmed", 2).await;
    assert_eq!(grams(&shop.needs(&first).await), [80.0, 100.0, 0.0, 0.0]);
    assert_eq!(shop.reorder().await, json!([]));

    // A quote says what it would need, and promises nothing yet.
    let quote = shop.order("quote", 1).await;
    assert_eq!(grams(&shop.needs(&quote).await), [40.0, 100.0, 80.0, 20.0]);
    assert_eq!(grams(&shop.needs(&first).await), [80.0, 100.0, 0.0, 0.0]);
    assert_eq!(shop.reorder().await, json!([]));

    // Together they need more than there is: time to buy.
    let second = shop.order("printing", 1).await;
    assert_eq!(grams(&shop.needs(&second).await), [40.0, 100.0, 80.0, 20.0]);
    let list = shop.reorder().await;
    assert_eq!(list[0]["filament_id"], shop.black, "{list}");
    assert_eq!(list[0]["reasons"], json!(["orders"]));
    assert_eq!(list[0]["reason"], "orders need 120 g and 100 g is left");
    assert_eq!(list[0]["promised_g"], 120.0);

    // What's printed isn't needed any more.
    let path = format!(
        "/orders/{}/items/{}/printed",
        first["id"].as_str().unwrap(),
        first["items"][0]["id"].as_str().unwrap()
    );
    let (status, o) = call(&shop.app, Method::PUT, &path, Some(json!({ "pieces": 1 }))).await;
    assert_eq!(status, StatusCode::OK, "{o}");
    assert_eq!(grams(&shop.needs(&first).await), [40.0, 100.0, 40.0, 0.0]);
    assert_eq!(shop.reorder().await, json!([]));

    // Past printing, an order needs none.
    let path = format!("/orders/{}/status", first["id"].as_str().unwrap());
    call(
        &shop.app,
        Method::POST,
        &path,
        Some(json!({ "status": "ready" })),
    )
    .await;
    assert_eq!(shop.needs(&first).await["filaments"], json!([]));
    assert_eq!(grams(&shop.needs(&second).await), [40.0, 100.0, 0.0, 0.0]);
}

#[tokio::test]
async fn several_pieces_share_a_plate() {
    let shop = shop().await;
    let (_, p) = call(
        &shop.app,
        Method::POST,
        "/products",
        Some(
            json!({ "name": "Clip", "model_id": shop.model, "pieces_per_plate": 4,
                     "options": [{ "price": 1, "filament_id": shop.black }] }),
        ),
    )
    .await;
    let (_, o) = call(
        &shop.app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [
            { "description": "Clip", "quantity": 6, "model_id": shop.model,
              "filament_id": shop.black, "product_option_id": p["options"][0]["id"] },
            // Two plates a piece: 80 g each.
            { "description": "Big clip", "quantity": 1, "plates": 2, "model_id": shop.model,
              "filament_id": shop.black }
        ] })),
    )
    .await;
    assert_eq!(grams(&shop.needs(&o).await), [140.0, 100.0, 0.0, 40.0]);
}

#[tokio::test]
async fn what_cannot_be_worked_out_is_said() {
    let shop = shop().await;
    let (_, plain) = post_files(
        &shop.app,
        "/models",
        &[],
        &[(
            "Never sliced.stl",
            b"solid x
endsolid x
",
        )],
    )
    .await;
    let (status, o) = call(
        &shop.app,
        Method::POST,
        "/orders",
        Some(json!({ "status": "confirmed", "items": [
            { "description": "A", "model_id": plain["id"], "filament_id": shop.black },
            { "description": "B", "model_id": shop.model },
            { "description": "C", "filament_id": shop.black },
            // Not printed at all, so nothing to say.
            { "description": "Gift wrap" }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let n = shop.needs(&o).await;
    assert_eq!(n["filaments"], json!([]));
    let why: Vec<(&str, &str)> = n["uncounted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| {
            (
                u["description"].as_str().unwrap(),
                u["reason"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        why,
        [("A", "not_sliced"), ("B", "no_filament"), ("C", "no_model")]
    );
}

#[tokio::test]
async fn a_filament_with_no_spool_is_listed_while_the_shop_is_on() {
    let shop = shop().await;
    let (_, spools) = call(&shop.app, Method::GET, "/spools", None).await;
    let id = spools[0]["id"].as_str().unwrap().to_string();
    shop.order("confirmed", 1).await;
    call(
        &shop.app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -100 })),
    )
    .await;
    let list = shop.reorder().await;
    assert_eq!(list[0]["reason"], "orders need 40 g and 0 g is left");
    call(
        &shop.app,
        Method::PUT,
        "/orders/settings",
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(shop.reorder().await, json!([]));
}
