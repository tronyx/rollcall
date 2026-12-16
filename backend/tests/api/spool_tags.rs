//! NFC tags on spools, by serial number.

use super::*;

async fn spool(app: &Router, color: &str) -> String {
    let (status, s) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool(color, "#00ff00", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

async fn tags(app: &Router, id: &str) -> Value {
    let (status, s) = call(app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    s["tag_uids"].clone()
}

#[tokio::test]
async fn a_spool_has_several_tags() {
    let pool = test_db().await;
    let app = app(pool).await;
    let green = spool(&app, "Green").await;
    let blue = spool(&app, "Blue").await;
    assert_eq!(tags(&app, &green).await, json!([]));

    // A serial is kept in one form, however it's written.
    let link = |id: &str, body: Value| {
        let app = app.clone();
        let uri = format!("/spools/{id}/tags");
        async move { call(&app, Method::POST, &uri, Some(body)).await }
    };
    let (status, s) = link(&green, json!({ "uid": "04:a2:3b:4c" })).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["tag_uids"], json!(["04A23B4C"]));
    // Linking it again changes nothing; a second tag is added.
    let (status, _) = link(&green, json!({ "uid": "04A23B4C" })).await;
    assert_eq!(status, StatusCode::OK);
    let (_, s) = link(&green, json!({ "uid": "aa-bb" })).await;
    assert_eq!(s["tag_uids"], json!(["04A23B4C", "AABB"]));
    let (status, _) = link(&green, json!({ "uid": "not hex" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Found by any of its serials.
    let (status, s) = call(&app, Method::GET, "/spools/by-tag/04-a2-3b-4c", None).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["id"], json!(green));
    let (_, s) = call(&app, Method::GET, "/spools/by-tag/AABB", None).await;
    assert_eq!(s["id"], json!(green));
    let (status, _) = call(&app, Method::GET, "/spools/by-tag/FFFF", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A tag is on one spool: moving it needs saying so.
    let (status, r) = link(&blue, json!({ "uid": "04A23B4C" })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{r}");
    assert_eq!(r["error"]["code"], "tag_on_other_spool");
    assert_eq!(r["spool"]["id"], json!(green));
    assert!(
        r["spool"]["name"].as_str().unwrap().contains("Green"),
        "{r}"
    );
    assert_eq!(tags(&app, &blue).await, json!([]));
    let (status, s) = link(&blue, json!({ "uid": "04A23B4C", "move": true })).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["tag_uids"], json!(["04A23B4C"]));
    assert_eq!(tags(&app, &green).await, json!(["AABB"]));
    let (_, s) = call(&app, Method::GET, "/spools/by-tag/04a23b4c", None).await;
    assert_eq!(s["id"], json!(blue));

    // Taking a tag off.
    let uri = format!("/spools/{blue}/tags/04:A2:3B:4C");
    let (status, s) = call(&app, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["tag_uids"], json!([]));
    let (status, _) = call(&app, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Not from a spool it isn't on.
    let uri = format!("/spools/{blue}/tags/AABB");
    let (status, _) = call(&app, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(tags(&app, &green).await, json!(["AABB"]));

    // A deleted spool lets its tags go.
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{green}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, s) = link(&blue, json!({ "uid": "AABB" })).await;
    assert_eq!(status, StatusCode::OK, "{s}");
}

#[tokio::test]
async fn merging_keeps_the_tags() {
    let pool = test_db().await;
    let app = app(pool).await;
    let a = spool(&app, "Green").await;
    let b = spool(&app, "Green").await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{b}/tags"),
        Some(json!({ "uid": "0A0B" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, s) = call(
        &app,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["tag_uids"], json!(["0A0B"]));
}

#[tokio::test]
async fn tags_are_each_accounts_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let hers = spool(&alice, "Red").await;
    let his = spool(&bob, "Blue").await;
    let (status, _) = call(
        &alice,
        Method::POST,
        &format!("/spools/{hers}/tags"),
        Some(json!({ "uid": "C0FFEE" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Bob doesn't find Alice's spool by its tag, and can't change her tags.
    let (status, _) = call(&bob, Method::GET, "/spools/by-tag/C0FFEE", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::DELETE,
        &format!("/spools/{hers}/tags/C0FFEE"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The same tag on his own spool is his own business.
    let (status, s) = call(
        &bob,
        Method::POST,
        &format!("/spools/{his}/tags"),
        Some(json!({ "uid": "C0FFEE" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, s) = call(&bob, Method::GET, "/spools/by-tag/C0FFEE", None).await;
    assert_eq!(s["id"], json!(his));
    let (_, s) = call(&alice, Method::GET, "/spools/by-tag/C0FFEE", None).await;
    assert_eq!(s["id"], json!(hers));
}

#[tokio::test]
async fn a_tag_on_a_spool_you_cant_change_stays_there() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut locs = Vec::new();
    for name in ["Shared", "Private"] {
        let (_, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf" })),
        )
        .await;
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let mut ids = Vec::new();
    for (color, loc) in [("Red", &locs[0]), ("Blue", &locs[1])] {
        let mut body = new_spool(color, "#123456", 500.0);
        body["location_id"] = json!(loc);
        let (_, s) = call(&alice, Method::POST, "/spools", Some(body)).await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{}/shares", locs[0]),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &alice,
        Method::POST,
        &format!("/spools/{}/tags", ids[1]),
        Some(json!({ "uid": "BEEF" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Bob may change the shared spool, not the private one the tag is on:
    // he can't take it off there, and doesn't learn what that spool is.
    for body in [
        json!({ "uid": "BEEF" }),
        json!({ "uid": "BEEF", "move": true }),
    ] {
        let (status, r) = call(
            &bob,
            Method::POST,
            &format!("/spools/{}/tags", ids[0]),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{r}");
        assert!(!r.to_string().contains("Blue"), "{r}");
    }
    let (status, r) = call(
        &bob,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": ids[0], "tag_uid": "BEEF", "weight_g": 700 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{r}");
    assert_eq!(tags(&alice, &ids[1]).await, json!(["BEEF"]));
    assert_eq!(tags(&alice, &ids[0]).await, json!([]));
}

#[tokio::test]
async fn linking_at_once_from_two_places_works() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = spool(&app, "Green").await;
    // Two phones link the same tag at the same moment: both are told it's
    // linked, and it is, once.
    let uri = format!("/spools/{id}/tags");
    let tries = (0..6).map(|_| call(&app, Method::POST, &uri, Some(json!({ "uid": "ABCD" }))));
    // Links that wait on each other would hang here: fail instead.
    let answers = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        futures_util::future::join_all(tries),
    )
    .await
    .expect("linking at once took over a minute: the links wait on each other");
    for (status, r) in answers {
        assert_eq!(status, StatusCode::OK, "{r}");
    }
    assert_eq!(tags(&app, &id).await, json!(["ABCD"]));
}
