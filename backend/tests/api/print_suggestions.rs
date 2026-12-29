//! Finished prints offered to count toward open orders, with one press.

use super::*;

struct Shop {
    app: Router,
    pool: Db,
    model: String,
    spool: Value,
}

async fn shop() -> Shop {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let gcode = orca_gcode(&[("Bambu PLA Basic", "4")]);
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
    ]);
    let (_, m) = post_files(&app, "/models", &[], &[("Clip.gcode.3mf", &threemf)]).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 900.0)),
    )
    .await;
    Shop {
        app,
        pool,
        model: m["id"].as_str().unwrap().to_string(),
        spool,
    }
}

impl Shop {
    async fn order(&self, quantity: i32, due: Option<&str>, plates: i32) -> Value {
        let (status, o) = call(
            &self.app,
            Method::POST,
            "/orders",
            Some(json!({
                "status": "confirmed",
                "due_date": due,
                "items": [{ "description": "Clip", "quantity": quantity, "unit_price": 1,
                            "model_id": self.model, "plates": plates }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{o}");
        o
    }

    /// A finished print of the model, with its pieces set or not.
    async fn print(&self, pieces: Option<i32>, failed: bool) -> String {
        let (status, p) = call(
            &self.app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "name": "Clips", "filaments": [{ "spool_id": self.spool["id"], "grams": 4 }] })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        let id = p["id"].as_str().unwrap().to_string();
        self.pool
            .run(
                rollcall::db::q(
                    "UPDATE prints SET model_id = $1, pieces = $2, outcome = $3 WHERE id = $4",
                )
                .bind(uuid::Uuid::parse_str(&self.model).unwrap())
                .bind(pieces)
                .bind(if failed { "failed" } else { "success" })
                .bind(uuid::Uuid::parse_str(&id).unwrap()),
            )
            .await
            .unwrap();
        id
    }

    async fn suggestions(&self) -> Value {
        let (status, s) = call(&self.app, Method::GET, "/orders/print-suggestions", None).await;
        assert_eq!(status, StatusCode::OK, "{s}");
        s
    }
}

fn parts(s: &Value) -> Vec<(i64, i64)> {
    s["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["number"].as_i64().unwrap(), p["pieces"].as_i64().unwrap()))
        .collect()
}

#[tokio::test]
async fn a_print_goes_to_its_queue_entry_first_then_due_first() {
    let s = shop().await;
    let late = s.order(10, Some("2026-12-30"), 1).await;
    let soon = s.order(4, Some("2026-12-10"), 1).await;
    let queued = s.order(6, None, 1).await;
    // A queue entry for the order with no due date, at 8 pieces a copy.
    let (status, _) = call(
        &s.app,
        Method::POST,
        "/queue",
        Some(
            json!({ "model_id": s.model, "pieces_each": 8, "for_items": [
            { "order_item_id": queued["items"][0]["id"], "pieces": 6 }
        ] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let first = s.print(None, false).await;
    let second = s.print(Some(12), false).await;

    let list = s.suggestions().await;
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
    // No pieces set: the entry's 8. The queued order's 6, then 2 for the one due first.
    assert_eq!(list[0]["print_id"], first.as_str());
    assert_eq!(list[0]["pieces"], 8);
    let (q, n, l) = (
        queued["number"].as_i64().unwrap(),
        soon["number"].as_i64().unwrap(),
        late["number"].as_i64().unwrap(),
    );
    assert_eq!(parts(&list[0]), vec![(q, 6), (n, 2)]);
    // The second print's 12: what's left of the order due first, then the late one.
    assert_eq!(list[1]["print_id"], second.as_str());
    assert_eq!(parts(&list[1]), vec![(n, 2), (l, 10)]);

    // One press counts the first toward both orders.
    let (status, counted) = call(
        &s.app,
        Method::POST,
        &format!("/orders/print-suggestions/{first}/count"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{counted}");
    assert_eq!(parts(&counted), vec![(q, 6), (n, 2)]);
    let o = soon["id"].as_str().unwrap();
    let (_, order) = call(&s.app, Method::GET, &format!("/orders/{o}"), None).await;
    assert_eq!(order["items"][0]["printed"], 2, "{order}");
    let (_, history) = call(&s.app, Method::GET, &format!("/orders/{o}/history"), None).await;
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["action"] == "print_linked"),
        "{history}"
    );
    // Counted, it isn't offered again, and pressing again is a 404.
    let list = s.suggestions().await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(parts(&list[0]), vec![(n, 2), (l, 10)]);
    let (status, _) = call(
        &s.app,
        Method::POST,
        &format!("/orders/print-suggestions/{first}/count"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The undo is the usual unlink, and the print is offered again.
    let item = soon["items"][0]["id"].as_str().unwrap();
    let (status, _) = call(
        &s.app,
        Method::DELETE,
        &format!("/orders/{o}/items/{item}/prints/{first}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let qo = queued["id"].as_str().unwrap();
    let qi = queued["items"][0]["id"].as_str().unwrap();
    call(
        &s.app,
        Method::DELETE,
        &format!("/orders/{qo}/items/{qi}/prints/{first}"),
        None,
    )
    .await;
    assert_eq!(s.suggestions().await.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_print_not_for_an_order_stops_being_offered() {
    let s = shop().await;
    s.order(3, None, 1).await;
    let p = s.print(Some(3), false).await;
    let url = format!("/orders/print-suggestions/{p}/not-for-order");
    let (status, _) = call(
        &s.app,
        Method::PUT,
        &url,
        Some(json!({ "not_for_order": true })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(s.suggestions().await, json!([]));
    call(
        &s.app,
        Method::PUT,
        &url,
        Some(json!({ "not_for_order": false })),
    )
    .await;
    assert_eq!(s.suggestions().await.as_array().unwrap().len(), 1);
    let (status, _) = call(
        &s.app,
        Method::PUT,
        "/orders/print-suggestions/01a2c1d5-93fa-71a1-98f6-d36ce557dfab/not-for-order",
        Some(json!({ "not_for_order": true })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_finished_prints_made_after_the_order() {
    let s = shop().await;
    // A print from before the order, and a failed one after it.
    s.print(Some(5), false).await;
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let o = s.order(2, None, 3).await;
    s.print(Some(5), true).await;
    assert_eq!(s.suggestions().await, json!([]));
    // An item of three plates needs six plates: a print of four counts four.
    s.print(Some(4), false).await;
    let list = s.suggestions().await;
    assert_eq!(parts(&list[0]), vec![(o["number"].as_i64().unwrap(), 4)]);
}
