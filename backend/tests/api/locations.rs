//! Locations: nesting, adding many, moving and swapping spools, and the activity log.

use super::*;

#[tokio::test]
async fn a_move_swaps_or_moves_out_the_spool_that_is_there() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut locs = Vec::new();
    for (name, kind, capacity) in [
        ("AMS 1", "ams_slot", json!(1)),
        ("Rack", "shelf", json!(null)),
        ("Dry box", "dry_box", json!(null)),
    ] {
        let (status, l) = call(
            &app,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": kind, "capacity": capacity })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let (ams, shelf, box_) = (locs[0].clone(), locs[1].clone(), locs[2].clone());
    let add = |color: &'static str, at: Option<String>| {
        let app = app.clone();
        async move {
            let mut body = new_spool(color, "#123456", 500.0);
            body["location_id"] = json!(at);
            let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{s}");
            s["id"].as_str().unwrap().to_string()
        }
    };
    let red = add("Red", Some(ams.clone())).await;
    let blue = add("Blue", Some(shelf.clone())).await;
    let loose = add("Green", None).await;
    let at = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1["location_id"]
                .clone()
        }
    };

    // A swap: Blue takes the slot, and Red goes to the shelf Blue came from.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["spool"]["location_id"], ams.as_str());
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 1);
    assert_eq!(moved["moved_out"][0]["id"], red.as_str());
    assert_eq!(moved["moved_out"][0]["location_id"], shelf.as_str());
    assert_eq!(at(red.clone()).await, shelf.as_str());
    let (_, locations) = call(&app, Method::GET, "/locations", None).await;
    let slot = locations
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == ams.as_str())
        .unwrap();
    assert_eq!(slot["spools_here"], 1);
    // Both moves are in the activity feed.
    let (_, feed) = call(&app, Method::GET, "/activity", None).await;
    let moves = feed
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["action"] == "moved")
        .count();
    assert_eq!(moves, 2, "{feed}");

    // A spool from no location swaps too: the one there ends up in none.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"][0]["id"], blue.as_str());
    assert!(moved["moved_out"][0]["location_id"].is_null());
    assert_eq!(at(loose.clone()).await, ams.as_str());

    // "Move that one out to...": Red takes the slot, Green goes in the dry box.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{red}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": box_ })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"][0]["id"], loose.as_str());
    assert_eq!(at(loose.clone()).await, box_.as_str());
    assert_eq!(at(red.clone()).await, ams.as_str());

    // All or nothing: a place the other spool can't go stops both.
    let nowhere = uuid::Uuid::new_v4().to_string();
    let (status, refused) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": nowhere })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    // Moving it "out" to the slot itself makes no room.
    let (status, refused) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(at(loose.clone()).await, box_.as_str());
    assert_eq!(at(red.clone()).await, ams.as_str());

    // Left to themselves, the ones there stay (as a plain move always did),
    // and a used-up spool is never in the way.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 0);
    assert_eq!(at(red.clone()).await, ams.as_str());
    call(
        &app,
        Method::POST,
        &format!("/spools/{red}/weight"),
        Some(json!({ "kind": "correction", "delta_g": -500 })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": shelf })),
    )
    .await;
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 0);
    assert_eq!(at(red).await, ams.as_str());

    // Out of every location, and a spool that isn't there.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert!(moved["spool"]["location_id"].is_null());
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{nowhere}/move"),
        Some(json!({ "location_id": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn adds_many_locations_at_once() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, shelf) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    // One already taken is skipped, not duplicated.
    call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "dry box 3", "kind": "dry_box" })),
    )
    .await;
    let (status, made) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({
            "name": " Dry box ", "kind": "dry_box", "count": 12, "sort_order": 5,
            "parent_id": shelf["id"], "capacity": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let made = made.as_array().unwrap();
    assert_eq!(made.len(), 11);
    assert_eq!(made[0]["name"], "Dry box 1");
    assert_eq!(made[2]["name"], "Dry box 4");
    assert_eq!(made[10]["name"], "Dry box 12");
    assert!(
        made.iter()
            .all(|l| l["parent_id"] == shelf["id"] && l["capacity"] == 4 && l["kind"] == "dry_box")
    );
    assert_eq!(made[0]["sort_order"], 5);
    assert_eq!(made[10]["sort_order"], 16);

    // More later, from a starting number.
    let (status, more) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({ "name": "Dry box", "kind": "dry_box", "count": 2, "start": 13 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(more[1]["name"], "Dry box 14");
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    // And the shelf every account has.
    assert_eq!(all.as_array().unwrap().len(), 16);

    // All taken, too many, or no name.
    for (body, want) in [
        (
            json!({ "name": "Dry box", "count": 3 }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": "Bin", "count": 101 }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "Bin", "count": 0 }),
            StatusCode::BAD_REQUEST,
        ),
        (json!({ "name": " ", "count": 3 }), StatusCode::BAD_REQUEST),
    ] {
        let (status, _) = call(&app, Method::POST, "/locations/batch", Some(body)).await;
        assert_eq!(status, want);
    }
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(all.as_array().unwrap().len(), 16);
}

#[tokio::test]
async fn nested_locations_and_activity() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let post = |name: &str, extra: Value| {
        let mut body = json!({ "name": name, "kind": "shelf" });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body
    };
    let (_, garage) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post("Garage", json!({}))),
    )
    .await;
    let garage_id = garage["id"].as_str().unwrap().to_string();
    let (status, bx) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post(
            "Dry box",
            json!({ "parent_id": garage_id, "capacity": 2 }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bx}");
    assert_eq!(bx["parent_id"], garage_id.as_str());
    assert_eq!(bx["capacity"], 2);
    assert_eq!(bx["spools_here"], 0);
    let box_id = bx["id"].as_str().unwrap().to_string();
    // No loops, no zero capacity, and only your own locations as parents.
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{garage_id}"),
        Some(post("Garage", json!({ "parent_id": box_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post("Bin", json!({ "capacity": 0 }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(post("Mine", json!({ "parent_id": garage_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Two rolls in the box fill it.
    let mut body = new_spool("Red", "#ff0000", 0.0);
    body.as_object_mut().unwrap().remove("remaining_weight_g");
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    body["location_id"] = json!(box_id);
    let (_, red) = call(&alice, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    let find = |locs: &Value, id: &str| {
        locs.as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(find(&locs, &box_id)["spools_here"], 2);
    assert_eq!(find(&locs, &garage_id)["spools_here"], 0);
    // Filtering by the garage finds what's in the box on it.
    let (_, list) = call(
        &alice,
        Method::GET,
        &format!("/spools?location_id={garage_id}"),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    // Moving, weighing and deleting all show in the feed, with who did it.
    let edit = json!({
        "filament_id": red["filament_id"], "status": "sealed", "initial_weight_g": 2000,
        "currency": "USD", "spool_count": 2, "location_id": garage_id
    });
    let (status, moved) = call(
        &alice,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    call(
        &alice,
        Method::POST,
        &format!("/spools/{red_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -25 })),
    )
    .await;
    let (_, feed) = call(&alice, Method::GET, "/activity", None).await;
    let feed = feed.as_array().unwrap().clone();
    let actions: Vec<&str> = feed.iter().map(|a| a["action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["weight", "moved", "added"], "{feed:?}");
    assert_eq!(feed[0]["actor_username"], "alice");
    assert_eq!(feed[0]["by_me"], true);
    assert_eq!(feed[0]["spool_id"], red_id.as_str());
    assert!(
        feed[0]["detail"].as_str().unwrap().contains("−25 g"),
        "{}",
        feed[0]
    );
    assert_eq!(feed[1]["detail"], "Dry box → Garage");
    // Paging back.
    let (_, older) = call(
        &alice,
        Method::GET,
        &format!(
            "/activity?before={}&limit=1",
            feed[0]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(older.as_array().unwrap().len(), 1);
    assert_eq!(older[0]["action"], "moved");
    // Bob sees none of it until the garage is shared with him.
    let (_, none) = call(&bob, Method::GET, "/activity", None).await;
    assert_eq!(none, json!([]));
    call(
        &alice,
        Method::PUT,
        &format!("/locations/{garage_id}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    call(
        &bob,
        Method::POST,
        &format!("/spools/{red_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -5 })),
    )
    .await;
    let (_, feed) = call(&alice, Method::GET, "/activity?limit=1", None).await;
    assert_eq!(feed[0]["actor_username"], "bob");
    assert_eq!(feed[0]["by_me"], false);
    let (_, feed) = call(&bob, Method::GET, "/activity", None).await;
    assert_eq!(feed.as_array().unwrap().len(), 4, "{feed}");
    assert_eq!(feed[1]["owner_username"], "alice");
    // The box's parent isn't shared with Bob... the garage is, and has no parent.
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    assert_eq!(
        locs.as_array().unwrap().len(),
        2,
        "his shelf and the garage"
    );

    // Deleting the garage lifts the box to the top.
    let (status, _) = call(&alice, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, feed) = call(&alice, Method::GET, "/activity?limit=1", None).await;
    assert_eq!(feed[0]["action"], "deleted");
    assert!(feed[0]["spool_id"].is_null());
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{garage_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    assert!(find(&locs, &box_id)["parent_id"].is_null());
}

/// Dragging a location puts it in place: the ids given get their place in
/// the list as their sort order, all or nothing, and only your own.
#[tokio::test]
async fn locations_are_put_in_the_order_given() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut ids = Vec::new();
    for name in ["Shelf A", "Shelf B", "Shelf C"] {
        let (status, l) = call(
            &app,
            Method::POST,
            "/locations",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        ids.push(l["id"].as_str().unwrap().to_string());
    }
    let (_, theirs) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Bob's" })),
    )
    .await;

    let (status, list) = call(
        &app,
        Method::PUT,
        "/locations/order",
        Some(json!({ "ids": [ids[2], ids[0], ids[1]] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    // The shelf every account has comes first, at its sort order 0.
    assert_eq!(names, ["Shelf", "Shelf C", "Shelf A", "Shelf B"]);

    // Someone else's location stops the whole change.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/locations/order",
        Some(json!({ "ids": [ids[0], theirs["id"]] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, list) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(list[1]["name"], "Shelf C");

    let (status, _) = call(
        &app,
        Method::PUT,
        "/locations/order",
        Some(json!({ "ids": [ids[0], ids[0]] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Your own locations of the shelf kind, or named Shelf.
async fn shelves(app: &Router) -> Vec<Value> {
    let (_, all) = call(app, Method::GET, "/locations", None).await;
    all.as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["access"] == "owner"
                && (l["kind"] == "shelf"
                    || l["name"].as_str().unwrap().eq_ignore_ascii_case("shelf"))
        })
        .cloned()
        .collect()
}

#[tokio::test]
async fn every_new_account_has_its_shelf() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let mine = shelves(&alice).await;
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!(mine[0]["name"], "Shelf");
    assert_eq!(mine[0]["kind"], "shelf");
    assert_eq!(mine[0]["parent_id"], Value::Null);
    assert_eq!(mine[0]["is_shelf"], true);
    // It's the one the app puts new spools on.
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    assert_eq!(shelf["id"], mine[0]["id"]);
    // Making shelves at start-up adds none for an account that has one.
    let made = rollcall::repo::lookups::make_shelves(&pool).await.unwrap();
    assert_eq!(made, 0);
    assert_eq!(shelves(&alice).await.len(), 1);
}

#[tokio::test]
async fn shelves_are_made_once_for_accounts_without_one() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (carol, _) = as_user(&pool, "carol").await;
    // Accounts from before every account had a shelf have none.
    pool.run(rollcall::db::q("DELETE FROM locations"))
        .await
        .unwrap();
    // Bob has a shelf-kind location he renamed; Carol one named "shelf"
    // of another kind.
    let (status, _) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &carol,
        Method::POST,
        "/locations",
        Some(json!({ "name": "shelf", "kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let made = rollcall::repo::lookups::make_shelves(&pool).await.unwrap();
    assert_eq!(made, 1, "only Alice had none");
    let again = rollcall::repo::lookups::make_shelves(&pool).await.unwrap();
    assert_eq!(again, 0);
    let alices = shelves(&alice).await;
    assert_eq!(alices.len(), 1);
    assert_eq!(alices[0]["name"], "Shelf");
    let bobs = shelves(&bob).await;
    assert_eq!(bobs.len(), 1);
    assert_eq!(bobs[0]["name"], "Rack");
    let carols = shelves(&carol).await;
    assert_eq!(carols.len(), 1);
    assert_eq!(carols[0]["kind"], "other");
}

#[tokio::test]
async fn the_shelf_stays_put_but_can_be_renamed() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (_, shelf) = call(&alice, Method::POST, "/locations/shelf", None).await;
    let uri = format!("/locations/{}", shelf["id"].as_str().unwrap());

    // It can't be deleted.
    let (status, err) = call(&alice, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(
        err["error"]["message"],
        "The Shelf can't be deleted: it's where new spools and spools out of a printer go. \
         Rename it if you like."
    );

    // It can't go inside another location.
    let (_, garage) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Garage", "kind": "other" })),
    )
    .await;
    let garage_id = garage["id"].as_str().unwrap().to_string();
    let (status, err) = call(
        &alice,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Shelf", "kind": "shelf", "parent_id": garage_id })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    // Nor stop being of the shelf kind.
    let (status, err) = call(
        &alice,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Shelf", "kind": "dry_box" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");

    // It can be renamed, and stays the shelf.
    let (status, renamed) = call(
        &alice,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Main rack", "kind": "shelf", "description": "By the door" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["name"], "Main rack");
    assert_eq!(renamed["is_shelf"], true);
    let (_, still) = call(&alice, Method::POST, "/locations/shelf", None).await;
    assert_eq!(still["id"], shelf["id"]);
    assert_eq!(shelves(&alice).await.len(), 1);

    // Other locations still go, a second shelf-kind one too.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{garage_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, spare) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Spare shelf", "kind": "shelf" })),
    )
    .await;
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{}", spare["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// Your own Shelf, as the API marks it.
async fn the_shelf(app: &Router) -> Value {
    let (_, all) = call(app, Method::GET, "/locations", None).await;
    let marked: Vec<Value> = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["is_shelf"] == true)
        .cloned()
        .collect();
    assert_eq!(marked.len(), 1, "{all}");
    marked[0].clone()
}

async fn add_location(app: &Router, body: Value) -> String {
    let (status, l) = call(app, Method::POST, "/locations", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{l}");
    l["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_shelf_known_by_its_name_keeps_its_name_or_takes_the_kind() {
    let pool = test_db().await;
    let (carol, _) = as_user(&pool, "carol").await;
    pool.run(rollcall::db::q("DELETE FROM locations"))
        .await
        .unwrap();
    let garage = add_location(&carol, json!({ "name": "Garage", "kind": "other" })).await;
    let attic = add_location(&carol, json!({ "name": "Attic", "kind": "other" })).await;
    let shelf = add_location(
        &carol,
        json!({ "name": "shelf", "kind": "other", "parent_id": garage }),
    )
    .await;
    assert_eq!(the_shelf(&carol).await["id"], shelf.as_str());
    let uri = format!("/locations/{shelf}");

    // Already inside a location, it can move to another.
    let (status, moved) = call(
        &carol,
        Method::PUT,
        &uri,
        Some(json!({ "name": "shelf", "kind": "other", "parent_id": attic })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(the_shelf(&carol).await["id"], shelf.as_str());

    // Renamed, it would stop being the Shelf.
    let (status, err) = call(
        &carol,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Rack", "kind": "other", "parent_id": attic })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");

    // A new top-level location of the shelf kind would take its place.
    let (status, err) = call(
        &carol,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    let (status, err) = call(
        &carol,
        Method::POST,
        "/locations/batch",
        Some(json!({ "name": "Rack", "kind": "shelf", "count": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    // Inside another location it's fine.
    add_location(
        &carol,
        json!({ "name": "Rack", "kind": "shelf", "parent_id": garage }),
    )
    .await;

    // At the top and of the shelf kind, it can then be renamed.
    let (status, ok) = call(
        &carol,
        Method::PUT,
        &uri,
        Some(json!({ "name": "shelf", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    let (status, ok) = call(
        &carol,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Main rack", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(the_shelf(&carol).await["id"], shelf.as_str());
}

#[tokio::test]
async fn another_location_cant_take_the_shelfs_place() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    // Locations from before every account had a Shelf, older than the one
    // made at start-up.
    pool.run(rollcall::db::q("DELETE FROM locations"))
        .await
        .unwrap();
    let garage = add_location(&alice, json!({ "name": "Garage", "kind": "other" })).await;
    let rack = add_location(
        &alice,
        json!({ "name": "Rack", "kind": "shelf", "parent_id": garage }),
    )
    .await;
    assert_eq!(
        rollcall::repo::lookups::make_shelves(&pool).await.unwrap(),
        1
    );
    let shelf = the_shelf(&alice).await;
    assert_eq!(shelf["name"], "Shelf");

    // Rack moved to the top, or Garage made a shelf, would be the Shelf.
    let (status, err) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{rack}"),
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    let (status, err) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{garage}"),
        Some(json!({ "name": "Garage", "kind": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    // Deleting Garage would lift Rack to the top.
    let (status, err) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{garage}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    let (_, all) = call(&alice, Method::GET, "/locations", None).await;
    assert_eq!(all.as_array().unwrap().len(), 3, "nothing changed: {all}");
    assert_eq!(the_shelf(&alice).await["id"], shelf["id"]);

    // Changes that leave the Shelf alone still go through.
    let (status, ok) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{rack}"),
        Some(json!({ "name": "Top rack", "kind": "dry_box" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{garage}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(the_shelf(&alice).await["id"], shelf["id"]);
}

#[tokio::test]
async fn someone_elses_shelf_is_not_yours() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let alices = the_shelf(&alice).await;
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{}/shares", alices["id"].as_str().unwrap()),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, all) = call(&bob, Method::GET, "/locations", None).await;
    let shared = all
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == alices["id"])
        .unwrap();
    assert_eq!(shared["is_shelf"], false);
    assert_ne!(the_shelf(&bob).await["id"], alices["id"]);
}

#[tokio::test]
async fn the_first_account_keeps_an_older_shelf() {
    let pool = test_db().await;
    // A shelf from before accounts existed belongs to the first one.
    pool.run(
        rollcall::db::q(
            "INSERT INTO locations (id, name, kind, created_at, updated_at) \
             VALUES ($1, 'Old shelf', 'shelf', $2, $2)",
        )
        .bind(rollcall::db::new_id())
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let (alice, _) = as_user(&pool, "alice").await;
    let mine = shelves(&alice).await;
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!(mine[0]["name"], "Old shelf");
    assert_eq!(mine[0]["is_shelf"], true);
}
