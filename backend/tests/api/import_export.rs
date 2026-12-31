//! Getting data in and out: spools as CSV, HueForge, order emails and barcodes.

use super::*;

#[tokio::test]
async fn exports_filaments_for_hueforge() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut red = new_spool("Red", "#c8102e", 800.0);
    red["filament"]["td_value"] = json!(1.2);
    call(&app, Method::POST, "/spools", Some(red)).await;
    // No TD: left out.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000FF", 800.0)),
    )
    .await;
    // Used up: still listed, as not owned.
    let mut white = new_spool("White", "#FFFFFF", 0.0);
    white["filament"]["td_value"] = json!(5);
    white["status"] = json!("empty");
    call(&app, Method::POST, "/spools", Some(white)).await;

    let (status, csv) = get_text(&app, "/filaments/hueforge.csv").await;
    assert_eq!(status, StatusCode::OK);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "Brand,Type,Color,Name,TD,Tags,Secondary_Type,Secondary_Color,Secondary_Strength,Owned,Uuid"
    );
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(
        lines[1].starts_with("Bambu Lab,PETG,#C8102E,Red,1.2,,,,,TRUE,"),
        "{csv}"
    );
    assert!(
        lines[2].starts_with("Bambu Lab,PETG,#FFFFFF,White,5,,,,,FALSE,"),
        "{csv}"
    );

    // A name a spreadsheet would run as a formula is written as text.
    let mut risky = new_spool("=1+1", "#123456", 500.0);
    risky["filament"]["brand_name"] = json!("@brand");
    risky["filament"]["td_value"] = json!(2);
    call(&app, Method::POST, "/spools", Some(risky)).await;
    let (_, csv) = get_text(&app, "/filaments/hueforge.csv").await;
    assert!(
        csv.contains("\n'@brand,PETG,#123456,'=1+1,2,,,,,TRUE,"),
        "{csv}"
    );
}

#[tokio::test]
async fn reads_an_order_email() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/orders/parse",
        Some(json!({ "text": "Your order\nSUNLU PLA+ 1.75mm 1kg White\nQty: 3\n$18.99\nTotal: $56.97" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["brand_name"], "SUNLU");
    assert_eq!(items[0]["material_code"], "PLA+");
    assert_eq!(items[0]["color_name"], "White");
    assert_eq!(items[0]["quantity"], 3);
    assert_eq!(items[0]["unit_price"], 18.99);
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/parse",
        Some(json!({ "text": "x".repeat(300_000) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_scan_finds_the_box_in_the_catalog() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // Not loaded yet: no match, at once.
    let (status, scan) = call(&app, Method::GET, "/barcodes/8594173675339", None).await;
    assert_eq!(status, StatusCode::OK, "{scan}");
    assert_eq!(scan["catalog"], json!([]));

    let (status, _) = call(&app, Method::GET, "/catalog?q=black", None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, scan) = call(&app, Method::GET, "/barcodes/8594173675339", None).await;
    let found = scan["catalog"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{scan}");
    assert_eq!(found[0]["entry"]["brand_name"], "Prusament");
    assert_eq!(found[0]["entry"]["color_name"], "Galaxy Black");
    assert_eq!(found[0]["size"]["weight_g"], 1000.0);
    assert_eq!(found[0]["size"]["tare_g"], 193.0);
    assert_eq!(found[0]["size"]["barcodes"], json!(["8594173675339"]));

    // A code two catalog filaments carry lists both.
    let (_, scan) = call(&app, Method::GET, "/barcodes/5901234123457", None).await;
    assert_eq!(scan["catalog"].as_array().unwrap().len(), 2, "{scan}");
}

#[tokio::test]
async fn a_linked_code_doesnt_consult_the_catalog() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let fid = red["filament_id"].as_str().unwrap().to_string();
    call(&app, Method::GET, "/catalog?q=black", None).await;
    let (_, scan) = call(
        &app,
        Method::PUT,
        "/barcodes/8594173675339",
        Some(json!({ "filament_id": fid })),
    )
    .await;
    assert_eq!(scan["filament"]["id"], fid.as_str());
    let (_, scan) = call(&app, Method::GET, "/barcodes/8594173675339", None).await;
    assert_eq!(scan["filament"]["id"], fid.as_str());
    assert_eq!(scan["catalog"], json!([]));
}

#[tokio::test]
async fn saving_a_spool_links_its_box_barcodes() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let filament_of = |scan: &Value| scan["filament"]["id"].clone();

    // The codes sent are linked to the new spool's filament.
    let mut body = new_spool("Red", "#ff0000", 900.0);
    body["barcodes"] = json!(["6938936716518", "012345678905"]);
    let (status, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{red}");
    let (_, scan) = call(&app, Method::GET, "/barcodes/0012345678905", None).await;
    assert_eq!(filament_of(&scan), red["filament_id"]);

    // One you've linked keeps its link; a bad one is skipped.
    let mut body = new_spool("Blue", "#0000ff", 900.0);
    body["barcodes"] = json!(["", "a/b", "6938936716518", "4062497001234"]);
    let (status, blue) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{blue}");
    let (_, scan) = call(&app, Method::GET, "/barcodes/6938936716518", None).await;
    assert_eq!(filament_of(&scan), red["filament_id"]);
    let (_, scan) = call(&app, Method::GET, "/barcodes/4062497001234", None).await;
    assert_eq!(filament_of(&scan), blue["filament_id"]);
}

#[tokio::test]
async fn a_spool_for_another_owner_links_nothing() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    call(
        &alice,
        Method::PUT,
        &format!("/locations/{shelf_id}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    let mut body = new_spool("White", "fff", 500.0);
    body["location_id"] = json!(shelf_id);
    body["barcodes"] = json!(["4062497001234"]);
    let (status, added) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    for who in [&alice, &bob] {
        let (_, scan) = call(who, Method::GET, "/barcodes/4062497001234", None).await;
        assert_eq!(scan["filament"], Value::Null, "{scan}");
    }
}

#[tokio::test]
async fn scans_barcodes() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut body = new_spool("Red", "#ff0000", 900.0);
    body["label_code"] = json!("RC-0042");
    let (_, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let fid = red["filament_id"].as_str().unwrap().to_string();

    // A spool's label code finds the spool.
    let (status, scan) = call(&app, Method::GET, "/barcodes/rc-0042", None).await;
    assert_eq!(status, StatusCode::OK, "{scan}");
    assert_eq!(scan["spool_id"], red_id.as_str());
    assert_eq!(scan["filament"], Value::Null);

    // An unknown UPC: nothing yet. Link it to the filament.
    let (_, scan) = call(&app, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(scan["code"], "0012345678905");
    assert_eq!(scan["spool_id"], Value::Null);
    assert_eq!(scan["filament"], Value::Null);
    assert_eq!(scan["restock_from"], Value::Null);
    let (status, scan) = call(
        &app,
        Method::PUT,
        "/barcodes/012345678905",
        Some(json!({ "filament_id": fid })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scan}");
    assert_eq!(scan["filament"]["color_name"], "Red");
    assert_eq!(scan["spools"][0]["id"], red_id.as_str());
    assert_eq!(scan["restock_from"], red_id.as_str());
    // Used up, it isn't listed, but "Add another" still starts from it.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{red_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -900 })),
    )
    .await;
    assert_eq!(change["spool"]["status"], "empty", "{change}");
    let (_, scan) = call(&app, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(scan["spools"], json!([]));
    assert_eq!(scan["restock_from"], red_id.as_str());
    // The same code read as an EAN-13 finds it too.
    let (_, scan) = call(&app, Method::GET, "/barcodes/0012345678905", None).await;
    assert_eq!(scan["filament"]["id"], fid.as_str());
    let (_, codes) = call(
        &app,
        Method::GET,
        &format!("/filaments/{fid}/barcodes"),
        None,
    )
    .await;
    assert_eq!(codes, json!(["0012345678905"]));

    // Codes are each account's own; someone else's filament can't be linked.
    let (_, theirs) = call(&bob, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(theirs["filament"], Value::Null);
    let (status, _) = call(
        &bob,
        Method::PUT,
        "/barcodes/999",
        Some(json!({ "filament_id": fid })),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    let (status, _) = call(&app, Method::GET, "/barcodes/has%20space", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Unlinked, it's unknown again.
    let (status, _) = call(&app, Method::DELETE, "/barcodes/012345678905", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, scan) = call(&app, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(scan["filament"], Value::Null);
    let (status, _) = call(&app, Method::DELETE, "/barcodes/012345678905", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Sends a CSV file as the body.
async fn post_text(app: &Router, uri: &str, text: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("content-type", "text/csv")
        .body(Body::from(text.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get_text(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

/// Customers out to a spreadsheet: one row each, archived ones too, with
/// where they ship, what they spent and owe, and nothing a spreadsheet
/// would run as a formula.
#[tokio::test]
async fn customers_go_out_as_csv() {
    let app = app(test_db().await).await;
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({
            "name": "=HYPERLINK(\"x\")",
            "email": "sam@example.com",
            "addresses": [{ "label": "Home", "line1": "1 Main St", "city": "Springfield", "region": "IL", "postal_code": "62701", "country_code": "US" }]
        })),
    )
    .await;
    let (_, maple) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Jo Park", "kind": "business", "company": "Maple & Co." })),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/orders",
        Some(json!({ "customer_id": sam["id"], "items": [{ "description": "Sign", "unit_price": 30 }] })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/customers/{}/archive", maple["id"].as_str().unwrap()),
        None,
    )
    .await;
    let (status, csv) = get_text(&app, "/customers/export.csv").await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(
        rows[0],
        "name,kind,company,email,phone,ships_to,orders,last_ordered_on,spent,owed,tags,notes,added_on,archived_on"
    );
    assert_eq!(rows.len(), 3, "{csv}");
    let sam_row = rows.iter().find(|r| r.contains("sam@example.com")).unwrap();
    assert!(
        sam_row.starts_with("\"'=HYPERLINK(\"\"x\"\")\",person,,sam@example.com,"),
        "{sam_row}"
    );
    assert!(
        sam_row.contains("\"1 Main St, Springfield, IL, 62701, US\""),
        "{sam_row}"
    );
    assert!(sam_row.contains(",1,"), "{sam_row}");
    let maple_row = rows.iter().find(|r| r.contains("Maple")).unwrap();
    assert!(
        maple_row.starts_with("Jo Park,business,Maple & Co.,"),
        "{maple_row}"
    );
    assert!(!maple_row.ends_with(','), "archived on a day: {maple_row}");
}

/// A period's orders with their items, and its payments with their fees.
#[tokio::test]
async fn orders_and_payments_as_csv() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, sam) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "=Sam" })),
    )
    .await;
    let make = |body: Value| {
        let app = app.clone();
        async move {
            let (status, o) = call(&app, Method::POST, "/orders", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{o}");
            o
        }
    };
    let one = make(json!({
        "customer_id": sam["id"], "status": "confirmed", "currency": "USD",
        "ordered_on": "2026-03-01", "discount": 1, "shipping": 5, "tax": 2,
        "items": [
            { "description": "Dragon, red", "sku": "+D1", "quantity": 2, "unit_price": 12.5 },
            { "description": "Stand", "quantity": 1, "unit_price": 4 }
        ]
    }))
    .await;
    // Outside the period, a quote and a cancelled order.
    let item = json!([{ "description": "Other", "quantity": 1, "unit_price": 9 }]);
    make(json!({ "status": "confirmed", "ordered_on": "2026-04-01", "items": item })).await;
    make(json!({ "status": "quote", "ordered_on": "2026-03-02", "items": item })).await;
    let gone =
        make(json!({ "status": "confirmed", "ordered_on": "2026-03-02", "items": item })).await;

    let pay = |id: String, body: Value| {
        let app = app.clone();
        async move {
            let (status, o) = call(
                &app,
                Method::POST,
                &format!("/orders/{id}/payments"),
                Some(body),
            )
            .await;
            assert!(status.is_success(), "{o}");
            o
        }
    };
    let id = |o: &Value| o["id"].as_str().unwrap().to_string();
    pay(
        id(&one),
        json!({ "amount": 30, "paid_on": "2026-03-31", "method": "Card", "fee": 1.17, "note": "-x" }),
    )
    .await;
    pay(
        id(&one),
        json!({ "kind": "refund", "amount": 5, "paid_on": "2026-03-31" }),
    )
    .await;
    pay(id(&one), json!({ "amount": 1, "paid_on": "2026-04-01" })).await;
    let voided = pay(id(&one), json!({ "amount": 7, "paid_on": "2026-03-15" })).await;
    let bad = voided["payments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["amount"] == 7.0)
        .unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!(
            "/orders/{}/payments/{}/void",
            id(&one),
            bad["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert!(status.is_success());
    pay(id(&gone), json!({ "amount": 9, "paid_on": "2026-03-02" })).await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/orders/{}/status", id(&gone)),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let march = "from=2026-03-01&to=2026-03-31";
    let (status, csv) = get_text(&app, &format!("/orders/export.csv?{march}")).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(
        rows,
        [
            "order,invoice,ordered_on,status,customer,sold_on,sold_on_number,currency,item,sku,quantity,unit_price,item_total,discount,shipping,tax,tax_in_prices,total,credited,paid,owed,print_cost,fees,postage,other_costs,time_cost,profit",
            "1,1,2026-03-01,confirmed,'=Sam,,,USD,\"Dragon, red\",'+D1,2,12.50,25.00,1.00,5.00,2.00,0.00,35.00,0.00,26.00,9.00,,1.17,,0.00,0.00,",
            "1,1,2026-03-01,confirmed,'=Sam,,,USD,Stand,,1,4.00,4.00,,,,,,,,,,,,,,",
        ],
        "the order's own amounts once"
    );

    let (status, csv) = get_text(&app, &format!("/orders/payments.csv?{march}")).await;
    assert_eq!(status, StatusCode::OK, "{csv}");
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(
        rows[0],
        "date,kind,order,invoice,customer,sold_on,method,currency,amount,fee,after_fee,note"
    );
    // The cancelled order's money moved all the same; the voided one's didn't.
    assert_eq!(rows.len(), 4, "{csv}");
    assert!(
        rows[1].starts_with("2026-03-02,payment,4,") && rows[1].contains(",9.00,,9.00,"),
        "{csv}"
    );
    let march31 = &rows[2..];
    assert!(
        march31.contains(&"2026-03-31,payment,1,1,'=Sam,,Card,USD,30.00,1.17,28.83,'-x"),
        "{csv}"
    );
    assert!(
        march31.contains(&"2026-03-31,refund,1,1,'=Sam,,,USD,-5.00,,-5.00,"),
        "{csv}"
    );

    for path in ["export", "payments"] {
        let (status, _) = get_text(
            &app,
            &format!("/orders/{path}.csv?from=2026-03-31&to=2026-03-01"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

/// Spools in from a spreadsheet and back out; a bad row adds nothing.
#[tokio::test]
async fn spools_csv_import_and_export() {
    let pool = test_db().await;
    let app = app(pool).await;

    // A problem on any line adds nothing, and says where.
    let bad = "Brand,Material,Color,Initial weight g\nPolymaker,PLA,Black,1000\nEsun,N/A?,Red,1000\nEsun,PETG,Blue,-5\n";
    let (status, body) = post_text(&app, "/spools/import", bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Line 3") && msg.contains("Line 4"), "{msg}");
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    // A finish, a color or a color kind that isn't one is a problem too.
    for (cells, word) in [
        ("shiny,,", "finish"),
        (",#12345 #000000,", "color_hexes"),
        (",,striped", "multi_color"),
    ] {
        let bad = format!(
            "brand,material,color,initial_weight_g,finish,color_hexes,multi_color\n\
             Esun,PLA,Red,1000,{cells}\n"
        );
        let (status, body) = post_text(&app, "/spools/import", &bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let msg = body["error"]["message"].as_str().unwrap();
        assert!(msg.contains("Line 2") && msg.contains(word), "{msg}");
    }

    // A row that reads well but that the database then refuses (more left
    // than the spool holds) takes the rows before it back out with it, and
    // the location the file named: still nothing added, and the line named.
    let refused = "brand,material,color,location,spool_count,initial_weight_g,remaining_weight_g\n\
        Polymaker,PLA,Black,Shelf 9,1,1000,900\n\
        Polymaker,PLA,White,Shelf 9,1,1000,\n\
        Esun,PETG,Blue,,2,1000,1500\n\
        Esun,PETG,Green,,1,1000,\n";
    let (status, body) = post_text(&app, "/spools/import", refused).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("nothing was added") && msg.contains("Line 4"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");
    let (_, locations) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(
        locations.as_array().unwrap().len(),
        1,
        "only the shelf: {locations}"
    );
    let (_, filaments) = call(&app, Method::GET, "/filaments", None).await;
    assert_eq!(filaments.as_array().unwrap().len(), 0, "{filaments}");

    // A label code can't be on two rows, whatever its case.
    let twice = "label_code,brand,material,color,initial_weight_g\n\
        A-1,Polymaker,PLA,Black,1000\n\
        B-2,Polymaker,PLA,White,1000\n\
        a-1,Esun,PETG,Blue,1000\n";
    let (status, body) = post_text(&app, "/spools/import", twice).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("Line 4: label_code a-1 is also on line 2"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");

    let (status, body) = post_text(&app, "/spools/import", "brand,colour\nX,Y\n").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("colour")
    );

    let good = "\u{feff}brand,material,product,color,color_hex,status,location,initial_weight_g,remaining_weight_g,purchase_price,currency,purchase_date,discounted,discount_note,notes,refill\n\
        polymaker,pla,PolyTerra,Charcoal Black,222,active,Dry box 1,1000,640.5,19.99,usd,2026-10-01,yes,Black Friday,\"Note, with a comma\",yes\n\
        Esun,PETG,,Blue,,,,\"1,000\",,,,,,,,\n\
        ,,,,,,,,,,,,,,,\n";
    let (status, body) = post_text(&app, "/spools/import", good).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["created"], 2);

    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    let list = list.as_array().unwrap();
    let pt = list
        .iter()
        .find(|s| s["color_name"] == "Charcoal Black")
        .unwrap();
    assert_eq!(pt["brand_name"], "Polymaker");
    assert_eq!(pt["color_hex"], "#222222");
    assert_eq!(pt["status"], "active");
    assert_eq!(pt["location_name"], "Dry box 1");
    assert_eq!(pt["remaining_weight_g"], 640.5);
    assert_eq!(pt["currency"], "USD");
    assert_eq!(pt["discounted"], true);
    assert_eq!(pt["is_refill"], true);
    assert_eq!(pt["notes"], "Note, with a comma");
    let blue = list.iter().find(|s| s["color_name"] == "Blue").unwrap();
    assert_eq!(blue["initial_weight_g"], 1000.0);
    assert_eq!(blue["status"], "sealed");
    assert_eq!(blue["is_refill"], false);

    // Out again: a header and one line per spool, which imports as it is.
    let (status, csv) = get_text(&app, "/spools/export.csv").await;
    assert_eq!(status, StatusCode::OK);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(lines[0].starts_with("label_code,brand,material,product,color,"));
    assert!(csv.contains("Polymaker,PLA,PolyTerra,Charcoal Black,#222222,1.75,active,Dry box 1,1,1000,640.5,,true,19.99,USD,2026-10-01,,bought,true,Black Friday,,\"Note, with a comma\""), "{csv}");

    let (status, body) = post_text(&app, "/spools/import", &csv).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);
    let (_, again) = get_text(&app, "/spools/export.csv").await;
    let mut a: Vec<&str> = again.lines().skip(1).collect();
    a.sort();
    a.dedup();
    let mut b: Vec<&str> = lines[1..].to_vec();
    b.sort();
    assert_eq!(a, b);

    // A material the list doesn't have is added with its spool; the finish
    // is what the file says, or else what the names say; and a filament of
    // several colors has them all. (They're taken out again so the counts
    // below stay as they were.)
    let looks = "brand,material,product,color,color_hex,initial_weight_g,finish,color_hexes,multi_color\n\
        Extrudr,pctg cf,,Black,#111111,1000,,,\n\
        Esun,PLA,ePLA-Silk,Rainbow,,1000,,#ff0000 #00FF00;0000ff,gradient\n\
        Esun,PLA,,Silk Gold,#d4af37,1000,none,,\n\
        Esun,Nylon,,Natural,,1000,matte,,\n";
    let (status, body) = post_text(&app, "/spools/import", looks).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?q=extrudr", None).await;
    assert_eq!(list[0]["material_code"], "PCTG-CF");
    assert_eq!(list[0]["finish"], "carbon", "from the material's code");
    assert_eq!(list[0]["is_abrasive"], true);
    let (_, materials) = call(&app, Method::GET, "/materials", None).await;
    let new = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PCTG-CF")
        .expect("added by the import");
    assert_eq!(new["family"], "PETG");
    let (_, list) = call(&app, Method::GET, "/spools?q=rainbow", None).await;
    assert_eq!(list[0]["finish"], "silk", "from the product line");
    assert_eq!(list[0]["color_hex"], "#FF0000");
    assert_eq!(list[0]["color_hex_secondary"], "#00FF00");
    assert_eq!(
        list[0]["color_hexes"],
        json!(["#FF0000", "#00FF00", "#0000FF"])
    );
    assert_eq!(list[0]["multi_color"], "gradient");
    let (_, list) = call(&app, Method::GET, "/spools?q=silk%20gold", None).await;
    assert_eq!(list[0]["finish"], Value::Null, "the file said none");
    let (_, list) = call(&app, Method::GET, "/spools?q=natural", None).await;
    assert_eq!(list[0]["material_code"], "PA", "a plain name is its code");
    assert_eq!(list[0]["finish"], "matte");
    let (_, csv) = get_text(&app, "/spools/export.csv").await;
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with(",lot_number,notes,finish,color_hexes,multi_color"),
        "{csv}"
    );
    let line = csv.lines().find(|l| l.contains("Rainbow")).unwrap();
    assert!(
        line.ends_with(",silk,#FF0000 #00FF00 #0000FF,gradient"),
        "{line}"
    );
    let line = csv.lines().find(|l| l.contains("Extrudr")).unwrap();
    assert!(line.ends_with(",carbon,,"), "{line}");
    for q in ["extrudr", "rainbow", "silk%20gold", "natural"] {
        let (_, list) = call(&app, Method::GET, &format!("/spools?q={q}"), None).await;
        let uri = format!("/spools/{}", list[0]["id"].as_str().unwrap());
        let (status, _) = call(&app, Method::DELETE, &uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    // Nor on a row and a spool you already have.
    let labelled = "label_code,brand,material,color,initial_weight_g\nC-3,Esun,PETG,Red,1000\n";
    let (status, body) = post_text(&app, "/spools/import", labelled).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let again = "label_code,brand,material,color,initial_weight_g\n\
        D-4,Esun,PETG,Orange,1000\nc-3,Esun,PETG,Red,1000\n";
    let (status, body) = post_text(&app, "/spools/import", again).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("Line 3: label_code c-3 is already on"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 5);

    // Text a spreadsheet would run as a formula is written with a ' in
    // front, and reads back as it was. Numbers aren't touched.
    let mut risky = new_spool("-Blue-", "#0000ff", 250.5);
    risky["filament"]["brand_name"] = json!("=Evil Corp");
    risky["filament"]["product_name"] = json!("+PLA");
    risky["vendor"] = json!("@shop");
    risky["discounted"] = json!(true);
    risky["discount_note"] = json!("-20% Black Friday");
    risky["notes"] = json!("=HYPERLINK(A1)");
    risky["lot_number"] = json!("'=kept");
    let (status, made) = call(&app, Method::POST, "/spools", Some(risky)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, csv) = get_text(&app, "/spools/export.csv").await;
    let line = csv.lines().find(|l| l.contains("Evil Corp")).unwrap();
    assert_eq!(
        line,
        ",'=Evil Corp,PETG,'+PLA,'-Blue-,#0000FF,1.75,sealed,,1,1000,250.5,250,false,19.99,USD,,\
         '@shop,bought,true,'-20% Black Friday,''=kept,'=HYPERLINK(A1),,,"
    );
    let only = format!("{}\n{line}\n", csv.lines().next().unwrap());
    let (status, body) = post_text(&app, "/spools/import", &only).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?q=evil", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    for s in list {
        assert_eq!(s["brand_name"], "=Evil Corp");
        assert_eq!(s["product_name"], "+PLA");
        assert_eq!(s["color_name"], "-Blue-");
        assert_eq!(s["vendor"], "@shop");
        assert_eq!(s["discount_note"], "-20% Black Friday");
        assert_eq!(s["lot_number"], "'=kept");
        assert_eq!(s["notes"], "=HYPERLINK(A1)");
        assert_eq!(s["remaining_weight_g"], 250.5);
    }
}

/// HueForge models one color, so a filament with several is left out of
/// its file whatever the number, never written as its first color.
#[tokio::test]
async fn hueforge_leaves_out_filaments_of_several_colors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut red = new_spool("Red", "#c8102e", 800.0);
    red["filament"]["td_value"] = json!(1.2);
    call(&app, Method::POST, "/spools", Some(red)).await;
    for (name, colors) in [
        ("Duo", json!(["#ff0000", "#0000ff"])),
        (
            "Rainbow",
            json!(["#ff0000", "#00ff00", "#0000ff", "#ffff00"]),
        ),
    ] {
        let mut spool = new_spool(name, "#ff0000", 800.0);
        spool["filament"]["td_value"] = json!(2);
        spool["filament"]["color_hexes"] = colors;
        let (status, made) = call(&app, Method::POST, "/spools", Some(spool)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }

    let req = Request::builder()
        .uri("/filaments/hueforge.csv")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["x-skipped"], "2");
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let csv = String::from_utf8(bytes.to_vec()).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 2, "{csv}");
    assert!(lines[1].contains(",#C8102E,Red,1.2,"), "{csv}");
}

/// A row with the status `drying` starts a drying run for its spool, in no
/// dryer, for as long and as hot as its filament says (PLA: 8 h at 50°C),
/// as adding a drying spool does.
#[tokio::test]
async fn a_drying_row_starts_a_run() {
    let app = app(test_db().await).await;
    let csv = "brand,material,color,initial_weight_g,status\n\
        Polymaker,PLA,Black,1000,drying\n\
        Polymaker,PLA,White,1000,sealed\n";
    let (status, body) = post_text(&app, "/spools/import", csv).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    for s in list.as_array().unwrap() {
        let id = s["id"].as_str().unwrap();
        let (_, d) = call(&app, Method::GET, &format!("/spools/{id}/drying"), None).await;
        let runs = d["sessions"].as_array().unwrap();
        if s["status"] == "drying" {
            assert_eq!(runs.len(), 1, "{d}");
            assert!(runs[0]["ended_at"].is_null(), "{d}");
            assert!(runs[0]["dryer_id"].is_null(), "{d}");
            assert_eq!(runs[0]["planned_min"], 480, "{d}");
            assert_eq!(runs[0]["temperature_c"], 50, "{d}");
        } else {
            assert!(runs.is_empty(), "{d}");
        }
    }
    let (_, running) = call(&app, Method::GET, "/spools/drying", None).await;
    assert_eq!(running.as_array().unwrap().len(), 1, "{running}");
}
