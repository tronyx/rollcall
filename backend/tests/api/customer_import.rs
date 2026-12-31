//! Adding many customers at once, from a file the browser read: checked
//! first, all or none, and never the same one twice.

use super::*;

async fn import(app: &Router, customers: Value, check: bool) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        "/customers/import",
        Some(json!({ "customers": customers, "check": check })),
    )
    .await
}

async fn count(app: &Router) -> usize {
    let (_, list) = call(app, Method::GET, "/customers", None).await;
    list.as_array().unwrap().len()
}

#[tokio::test]
async fn a_file_of_customers_is_checked_then_added() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let file = json!([
        { "name": "Dana Reed", "email": "dana@example.com", "phone": "555 0100 200",
          "tags": ["wholesale"],
          "addresses": [{ "label": "Home", "line1": "1 Elm St", "city": "Austin",
                          "region": "TX", "postal_code": "78704", "country_code": "US" }] },
        { "name": "", "kind": "business", "company": "Maple & Co." }
    ]);

    // Checking says what would happen, and saves nothing.
    let (status, said) = import(&app, file.clone(), true).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said, json!({ "created": 2, "skipped": [] }));
    assert_eq!(count(&app).await, 0);

    let (status, said) = import(&app, file.clone(), false).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(said["created"], 2);
    let (_, list) = call(&app, Method::GET, "/customers", None).await;
    assert_eq!(list[0]["name"], "Dana Reed");
    assert_eq!(list[0]["tags"], json!(["wholesale"]));
    assert_eq!(list[0]["addresses"][0]["line1"], "1 Elm St");
    assert_eq!(list[1]["name"], "Maple & Co.");

    // The same file again adds no one.
    let (_, said) = import(&app, file, false).await;
    assert_eq!(said["created"], 0);
    assert_eq!(said["skipped"][0]["row"], 1);
    assert_eq!(said["skipped"][0]["on"], "email");
    assert_eq!(said["skipped"][0]["customer_id"], list[0]["id"]);
    assert_eq!(said["skipped"][1]["on"], "name");
    assert_eq!(count(&app).await, 2);
}

#[tokio::test]
async fn an_import_tells_the_same_customer_from_a_namesake() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Dana Reed", "email": "dana@example.com", "phone": "5550100200" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, said) = import(
        &app,
        json!([
            // The same email, spelled in another case, whatever the name.
            { "name": "D. Reed", "email": " DANA@example.com" },
            // Another email: someone else, even with the same name and phone.
            { "name": "Dana Reed", "email": "other@example.com", "phone": "5550100200" },
            // No email: the same name and phone is them, the phone alone isn't.
            { "name": "dana  reed", "phone": "(555) 010-0200" },
            { "name": "Lee Reed", "phone": "555 010 0200" },
            // Twice in the file.
            { "name": "Kim", "email": "kim@example.com" },
            { "name": "Kim B", "email": "Kim@example.com" }
        ]),
        false,
    )
    .await;
    assert_eq!(said["created"], 3, "{said}");
    let skipped: Vec<_> = said["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["row"].as_i64().unwrap(),
                s["on"].as_str().unwrap(),
                s["customer_id"].is_null(),
            )
        })
        .collect();
    assert_eq!(
        skipped,
        [(1, "email", false), (3, "phone", false), (6, "email", true)]
    );
}

#[tokio::test]
async fn one_wrong_row_adds_no_one() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "sam").await;
    let file = json!([
        { "name": "Dana" },
        { "name": "Lee", "addresses": [{ "label": "Home", "line1": "2 Oak St", "country_code": "USA" }] }
    ]);
    for check in [true, false] {
        let (status, said) = import(&app, file.clone(), check).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{said}");
        let text = said.to_string();
        assert!(text.contains("customer 2 (Lee)"), "{text}");
    }
    assert_eq!(count(&app).await, 0);

    // Nothing to add, or too many at once.
    let (status, _) = import(&app, json!([]), false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let many: Vec<Value> = (0..5001)
        .map(|i| json!({ "name": i.to_string() }))
        .collect();
    let (status, _) = import(&app, json!(many), true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_import_stays_in_your_own_shop() {
    let pool = test_db().await;
    let (sam, _) = as_user(&pool, "sam").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let file = json!([{ "name": "Dana", "email": "dana@example.com" }]);
    import(&sam, file.clone(), false).await;
    // Someone else's customer isn't a match, and isn't given away.
    let (_, said) = import(&bob, file, false).await;
    assert_eq!(said, json!({ "created": 1, "skipped": [] }));
    assert_eq!(count(&sam).await, 1);
}
