//! Inviting someone into a shop: nothing changes for them until they accept,
//! they can say no, the owner can take an invite back, an invite runs out
//! after two weeks, and a member can always leave.

use super::*;
use chrono::Duration;

fn invite(who: &str, role: &str) -> Value {
    json!({ "username": who, "role": role })
}

async fn shop_id(app: &Router) -> String {
    let (_, shop) = call(app, Method::GET, "/orders/shop", None).await;
    shop["owner_id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn an_invite_waits_for_its_answer() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (sam, sam_id) = as_user(&pool, "sam").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let alice_shop = shop_id(&alice).await;
    let (status, own) = call(
        &sam,
        Method::POST,
        "/customers",
        Some(json!({ "name": "Sam's customer" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{own}");

    let (status, sent) = call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(invite("sam", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    assert_eq!(sent["user_id"], sam_id.as_str());
    assert_eq!(sent["username"], "sam");
    assert_eq!(sent["role"], "staff");
    assert!(sent["expires_at"].is_string(), "{sent}");

    // Until sam answers, sam works in their own shop.
    let (_, shop) = call(&sam, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "owner");
    let (_, mine) = call(&sam, Method::GET, "/customers", None).await;
    assert_eq!(mine[0]["name"], "Sam's customer");
    let (_, members) = call(&alice, Method::GET, "/orders/members", None).await;
    assert_eq!(members, json!([]));
    let (_, pending) = call(&alice, Method::GET, "/orders/invites", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    let (_, got) = call(&sam, Method::GET, "/orders/shop/invites", None).await;
    assert_eq!(got.as_array().unwrap().len(), 1, "{got}");
    assert_eq!(got[0]["owner_id"], alice_shop.as_str());
    assert_eq!(got[0]["owner_name"], "alice");
    assert_eq!(got[0]["role"], "staff");

    // Only sam can answer it.
    let accept = format!("/orders/shop/invites/{alice_shop}/accept");
    let (status, _) = call(&bob, Method::POST, &accept, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, shop) = call(&bob, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "owner");

    // Sam says no.
    let decline = format!("/orders/shop/invites/{alice_shop}");
    let (status, _) = call(&sam, Method::DELETE, &decline, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, pending) = call(&alice, Method::GET, "/orders/invites", None).await;
    assert_eq!(pending, json!([]));
    let (status, _) = call(&sam, Method::POST, &accept, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&sam, Method::DELETE, &decline, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Alice asks again, then takes it back.
    call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(invite("sam", "staff")),
    )
    .await;
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/orders/invites/{sam_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, got) = call(&sam, Method::GET, "/orders/shop/invites", None).await;
    assert_eq!(got, json!([]));
    let (status, _) = call(&sam, Method::POST, &accept, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Asking twice keeps one invite, with the last role.
    for role in ["staff", "viewer"] {
        let (status, _) = call(
            &alice,
            Method::POST,
            "/orders/invites",
            Some(invite("sam", role)),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (_, pending) = call(&alice, Method::GET, "/orders/invites", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    assert_eq!(pending[0]["role"], "viewer");

    // Sam says yes: now in alice's shop, and the invite is used up.
    let (status, shop) = call(&sam, Method::POST, &accept, None).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["owner_name"], "alice");
    assert_eq!(shop["role"], "viewer");
    let (_, members) = call(&alice, Method::GET, "/orders/members", None).await;
    assert_eq!(members[0]["username"], "sam");
    let (_, pending) = call(&alice, Method::GET, "/orders/invites", None).await;
    assert_eq!(pending, json!([]));
    let (status, _) = call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(invite("sam", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "already in the shop");
    // A member doesn't invite anyone.
    let (status, _) = call(
        &sam,
        Method::POST,
        "/orders/invites",
        Some(invite("bob", "staff")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sam leaves, and is back in their own shop.
    let (status, _) = call(&sam, Method::DELETE, "/orders/shop", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, shop) = call(&sam, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "owner");
    let (_, mine) = call(&sam, Method::GET, "/customers", None).await;
    assert_eq!(mine[0]["name"], "Sam's customer");
    let (_, members) = call(&alice, Method::GET, "/orders/members", None).await;
    assert_eq!(members, json!([]));
    // An owner has no shop to leave.
    let (status, _) = call(&sam, Method::DELETE, "/orders/shop", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn accepting_checks_both_shops_again() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (sam, _) = as_user(&pool, "sam").await;
    let (val, _) = as_user(&pool, "val").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (kim, _) = as_user(&pool, "kim").await;
    let alice_shop = shop_id(&alice).await;
    let sam_shop = shop_id(&sam).await;
    let bob_shop = shop_id(&bob).await;
    let accept = |shop: &str| format!("/orders/shop/invites/{shop}/accept");

    // Inviting tells nothing about the other login's shops.
    call(
        &sam,
        Method::POST,
        "/orders/invites",
        Some(invite("val", "staff")),
    )
    .await;
    let (status, _) = call(&val, Method::POST, &accept(&sam_shop), None).await;
    assert_eq!(status, StatusCode::OK);
    for who in ["sam", "val"] {
        let (status, e) = call(
            &alice,
            Method::POST,
            "/orders/invites",
            Some(invite(who, "staff")),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{who}: {e}");
    }
    // But sam shares their own shop, and val works in sam's.
    let (status, e) = call(&sam, Method::POST, &accept(&alice_shop), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, e) = call(&val, Method::POST, &accept(&alice_shop), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (_, shop) = call(&val, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["owner_name"], "sam");

    // An owner who joins another shop no longer shares their own: the
    // invites they sent go.
    call(
        &bob,
        Method::POST,
        "/orders/invites",
        Some(invite("kim", "staff")),
    )
    .await;
    let (status, _) = call(&bob, Method::POST, &accept(&alice_shop), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "alice never asked bob");
    call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(invite("bob", "staff")),
    )
    .await;
    let (status, _) = call(&bob, Method::POST, &accept(&alice_shop), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, got) = call(&kim, Method::GET, "/orders/shop/invites", None).await;
    assert_eq!(got, json!([]));
    let (status, _) = call(&kim, Method::POST, &accept(&bob_shop), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, shop) = call(&kim, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "owner");
}

#[tokio::test]
async fn an_invite_runs_out_after_two_weeks() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (sam, _) = as_user(&pool, "sam").await;
    let alice_shop = shop_id(&alice).await;
    call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(invite("sam", "staff")),
    )
    .await;
    pool.run(
        rollcall::db::q("UPDATE shop_invites SET created_at = $1")
            .bind(rollcall::db::now() - Duration::days(14) - Duration::minutes(1)),
    )
    .await
    .unwrap();
    let (_, got) = call(&sam, Method::GET, "/orders/shop/invites", None).await;
    assert_eq!(got, json!([]));
    let (_, pending) = call(&alice, Method::GET, "/orders/invites", None).await;
    assert_eq!(pending, json!([]));
    let (status, _) = call(
        &sam,
        Method::POST,
        &format!("/orders/shop/invites/{alice_shop}/accept"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, shop) = call(&sam, Method::GET, "/orders/shop", None).await;
    assert_eq!(shop["role"], "owner");
}
