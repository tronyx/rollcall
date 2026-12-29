//! The order list by tab, sort and page, the board's counts, and the items
//! sold before.

use super::*;

/// An order at a stage; returns its number.
async fn order(app: &Router, body: Value) -> Value {
    let (status, o) = call(app, Method::POST, "/orders", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    o
}

/// The numbers a list answers, its next cursor and its total.
async fn list(app: &Router, query: &str) -> (Vec<i64>, Option<String>, Option<i64>) {
    let (status, headers, body) =
        send(app, Method::GET, &format!("/orders{query}"), None, None).await;
    assert_eq!(status, StatusCode::OK, "{query}: {body}");
    let numbers = body
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["number"].as_i64().unwrap())
        .collect();
    let header = |name: &str| headers.get(name).map(|v| v.to_str().unwrap().to_string());
    (
        numbers,
        header("x-next-cursor"),
        header("x-total-count").map(|t| t.parse().unwrap()),
    )
}

async fn numbers(app: &Router, query: &str) -> Vec<i64> {
    list(app, query).await.0
}

/// One order for each kind of tab: 1 confirmed, 2 printing, 3 assembling,
/// 4 ready, 5 a quote, 6 shipped and unpaid, 7 completed and paid (free),
/// 8 cancelled, 9 archived.
async fn board(app: &Router) {
    for (status, price) in [
        ("confirmed", 5),
        ("printing", 0),
        ("assembling", 0),
        ("ready", 0),
        ("quote", 5),
        ("shipped", 5),
        ("completed", 0),
        ("cancelled", 5),
        ("completed", 0),
    ] {
        let o = order(
            app,
            json!({ "status": status,
                    "items": [{ "description": "Vase", "quantity": 3, "unit_price": price }] }),
        )
        .await;
        if o["number"] == 9 {
            let uri = format!("/orders/{}/archive", o["id"].as_str().unwrap());
            let (status, a) = call(app, Method::POST, &uri, None).await;
            assert!(status.is_success(), "{a}");
        }
    }
}

#[tokio::test]
async fn each_tab_lists_its_own_orders() {
    let app = app(test_db().await).await;
    board(&app).await;
    for (view, want) in [
        ("to_print", vec![1]),
        ("printing", vec![3, 2]),
        ("to_send", vec![4]),
        ("unpaid", vec![6, 1]),
        ("quotes", vec![5]),
        ("done", vec![7]),
        ("cancelled", vec![8]),
        ("open", vec![6, 4, 3, 2, 1]),
        ("all", vec![8, 7, 6, 5, 4, 3, 2, 1]),
        ("archived", vec![9]),
    ] {
        assert_eq!(
            numbers(&app, &format!("?view={view}")).await,
            want,
            "{view}"
        );
    }
    // Paid off, the shipped one is done.
    let (_, unpaid) = call(&app, Method::GET, "/orders?view=unpaid&q=%236", None).await;
    let (status, o) = call(
        &app,
        Method::POST,
        &format!("/orders/{}/payments", unpaid[0]["id"].as_str().unwrap()),
        Some(json!({ "amount": 15, "paid_on": "2026-03-01" })),
    )
    .await;
    assert!(status.is_success(), "{o}");
    assert_eq!(numbers(&app, "?view=unpaid").await, vec![1]);
    assert_eq!(numbers(&app, "?view=done").await, vec![7, 6]);
    // Without any of it, the whole list, newest first, as it always was.
    let (all, next, _) = list(&app, "").await;
    assert_eq!(all, vec![9, 8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(next, None);
    assert_eq!(numbers(&app, "?status=printing,ready").await, vec![4, 2]);
    let (status, _) = call(&app, Method::GET, "/orders?view=nope", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_counts_cover_every_order_and_only_one_customers_when_asked() {
    let app = app(test_db().await).await;
    let (_, empty) = call(&app, Method::GET, "/orders/board", None).await;
    assert_eq!(empty["orders"], 0, "{empty}");
    board(&app).await;
    let (_, ann) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Ann" })),
    )
    .await;
    let ann = ann["id"].as_str().unwrap();
    let mine = order(
        &app,
        json!({ "status": "printing", "customer_id": ann, "due_date": "2026-03-10",
                "items": [{ "description": "Lamp", "quantity": 4, "plates": 2 }] }),
    )
    .await;
    // Three printed by hand of four.
    let uri = format!(
        "/orders/{}/items/{}/printed",
        mine["id"].as_str().unwrap(),
        mine["items"][0]["id"].as_str().unwrap()
    );
    let (status, o) = call(&app, Method::PUT, &uri, Some(json!({ "pieces": 3 }))).await;
    assert_eq!(status, StatusCode::OK, "{o}");

    let (status, b) = call(&app, Method::GET, "/orders/board?today=2026-03-11", None).await;
    assert_eq!(status, StatusCode::OK, "{b}");
    assert_eq!(b["orders"], 10);
    assert_eq!(
        b["views"],
        json!({ "to_print": 1, "printing": 3, "to_send": 1, "unpaid": 2, "quotes": 1,
                "done": 1, "cancelled": 1, "all": 9, "archived": 1, "open": 6 })
    );
    // 3 each on orders 1, 2, 3, 4 and 6, and one lamp.
    assert_eq!(b["to_print_pieces"], 16);
    assert_eq!(b["late"], 1);

    // Due today isn't late, and one customer's are theirs alone.
    let uri = format!("/orders/board?today=2026-03-10&customer_id={ann}");
    let (_, b) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(b["late"], 0, "{b}");
    assert_eq!(b["orders"], 1);
    assert_eq!(b["views"]["all"], 1);
    assert_eq!(b["to_print_pieces"], 1);
}

#[tokio::test]
async fn pages_follow_the_sort_without_gaps_or_repeats() {
    let app = app(test_db().await).await;
    let mut customers = Vec::new();
    for name in ["zoe", "Adam"] {
        let (_, c) = call(
            &app,
            Method::POST,
            "/customers",
            Some(json!({ "name": name })),
        )
        .await;
        customers.push(c["id"].clone());
    }
    for (who, due) in [
        (Some(0), None),
        (Some(1), Some("2026-05-02")),
        (None, Some("2026-05-01")),
        (Some(1), Some("2026-05-02")),
        (None, None),
    ] {
        order(
            &app,
            json!({ "status": "confirmed", "due_date": due,
                    "customer_id": who.map(|w: usize| customers[w].clone()),
                    "items": [{ "description": "Vase" }] }),
        )
        .await;
    }
    for (sort, want) in [
        ("due", vec![3, 2, 4, 1, 5]),
        ("newest", vec![5, 4, 3, 2, 1]),
        ("number", vec![5, 4, 3, 2, 1]),
        ("customer", vec![4, 2, 1, 5, 3]),
    ] {
        assert_eq!(
            numbers(&app, &format!("?sort={sort}")).await,
            want,
            "{sort}"
        );
        let mut got = Vec::new();
        let mut at = String::new();
        loop {
            let (page, next, total) = list(&app, &format!("?sort={sort}&limit=2{at}")).await;
            assert!(page.len() <= 2);
            assert_eq!(total, Some(5));
            got.extend(page);
            let Some(next) = next else { break };
            at = format!("&cursor={next}");
        }
        assert_eq!(got, want, "{sort}");
    }
    // A page has the whole of each order, and one that leaves the tab
    // between pages isn't a gap.
    let (_, headers, page) = send(
        &app,
        Method::GET,
        "/orders?view=to_print&sort=due&limit=2",
        None,
        None,
    )
    .await;
    assert_eq!(page[1]["customer_name"], "Adam");
    assert_eq!(page[1]["items"][0]["description"], "Vase");
    let gone = page[1]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{gone}/status"),
        Some(json!({ "status": "printing" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let next = headers["x-next-cursor"].to_str().unwrap();
    assert_eq!(
        numbers(
            &app,
            &format!("?view=to_print&sort=due&limit=2&cursor={next}")
        )
        .await,
        vec![4, 1]
    );
    let (status, _) = call(&app, Method::GET, "/orders?limit=2&cursor=zz", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_search_covers_every_page() {
    let app = app(test_db().await).await;
    for (item, notes) in [("Blue vase", "gift"), ("Lamp", ""), ("Vase", "Gift wrap")] {
        order(
            &app,
            json!({ "status": "confirmed", "notes": notes, "items": [{ "description": item }] }),
        )
        .await;
    }
    let (got, next, total) = list(&app, "?view=to_print&q=VASE%20gift&limit=1").await;
    assert_eq!((got, total), (vec![3], Some(2)));
    assert!(next.is_some());
    assert_eq!(numbers(&app, "?q=%232").await, vec![2]);
    assert_eq!(
        list(&app, "?q=nothing&limit=5").await,
        (vec![], None, Some(0))
    );
}

#[tokio::test]
async fn items_sold_before_come_once_each_with_their_newest_price() {
    let app = app(test_db().await).await;
    for items in [
        json!([{ "description": "Dice tower", "unit_price": 20 }]),
        json!([{ "description": "dice  Towers", "unit_price": 25 },
               { "description": "Glass", "unit_price": 4 }]),
        json!([{ "description": "Glasses", "unit_price": 5 }]),
    ] {
        order(&app, json!({ "items": items })).await;
    }
    let (status, got) = call(&app, Method::GET, "/orders/item-suggestions", None).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    let got: Vec<(&str, f64)> = got
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let price = &i["unit_price"];
            let price = price
                .as_f64()
                .or_else(|| price.as_str().and_then(|p| p.parse().ok()))
                .unwrap();
            (i["description"].as_str().unwrap(), price)
        })
        .collect();
    assert_eq!(got, vec![("Glasses", 5.0), ("dice  Towers", 25.0)]);
}
