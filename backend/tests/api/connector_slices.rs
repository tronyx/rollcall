//! Slices a Rollcall Connector passes on: `POST /connector/slice` with its
//! key, and the account an admin chooses for them.

use super::connectors::paired_connector;
use super::*;
use chrono::{DateTime, Duration, Utc};
use rollcall::db::{now, q};
use uuid::Uuid;

struct Setup {
    st: AppState,
    /// An admin, and the connector Workshop's id and key.
    admin: Router,
    me: Uuid,
    nobody: Router,
    id: String,
    key: String,
}

async fn setup() -> Setup {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (id, key) = paired_connector(&admin, &nobody, "Workshop").await;
    let tester = rollcall::repo::accounts::find_by_username(&st.pool, "tester").await;
    let me = tester.unwrap().unwrap().id;
    Setup {
        st,
        admin,
        me,
        nobody,
        id,
        key,
    }
}

impl Setup {
    async fn choose(&self, owner: Value) -> (StatusCode, Value) {
        call(
            &self.admin,
            Method::PATCH,
            &format!("/connectors/{}", self.id),
            Some(json!({ "slices_owner_id": owner })),
        )
        .await
    }

    async fn pass_on(&self, slice: Value) -> (StatusCode, Value) {
        let (status, _, body) = with_key(&self.nobody, &self.key, slice).await;
        (status, body)
    }

    async fn prints(&self, who: &Router) -> Vec<Value> {
        let (status, body) = call(who, Method::GET, "/prints", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.as_array().unwrap().clone()
    }
}

async fn with_key(app: &Router, key: &str, slice: Value) -> (StatusCode, HeaderMap, Value) {
    let bearer = (header::AUTHORIZATION, format!("Bearer {key}"));
    send(
        app,
        Method::POST,
        "/connector/slice",
        Some(slice),
        Some(bearer),
    )
    .await
}

fn sliced(name: &str, grams: &str, at: DateTime<Utc>) -> Value {
    json!({
        "id": Uuid::new_v4(),
        "name": format!("{name}.gcode"),
        "sliced_at": at,
        "gcode": orca_gcode(&[("Generic PLA", grams)]),
    })
}

fn names(prints: &[Value]) -> Vec<&str> {
    prints.iter().map(|p| p["name"].as_str().unwrap()).collect()
}

fn at(print: &Value) -> DateTime<Utc> {
    print["created_at"].as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn slices_are_off_until_an_admin_chooses_an_account() {
    let s = setup().await;
    let (_, all) = call(&s.admin, Method::GET, "/connectors", None).await;
    assert_eq!(all[0]["slices_owner_id"], Value::Null);
    let slice = sliced("Dragon", "12.5", now());
    let (status, body) = s.pass_on(slice.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], json!("slices_off"));
    assert!(s.prints(&s.admin).await.is_empty());

    let mut events = s.st.events.subscribe();
    let (status, body) = s.choose(json!(s.me)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["slices_owner_id"], json!(s.me));
    assert_eq!(body["name"], json!("Workshop"), "the name stays");
    // The same slice, kept and sent again.
    let (status, body) = s.pass_on(slice).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let prints = s.prints(&s.admin).await;
    assert_eq!(names(&prints), ["Dragon"]);
    assert_eq!(prints[0]["awaiting_print"], json!(true));
    let told = async {
        loop {
            let change = events.recv().await.unwrap();
            if change.topic == "prints" {
                return change.users.clone();
            }
        }
    };
    let users = tokio::time::timeout(std::time::Duration::from_secs(5), told).await;
    assert_eq!(users.unwrap(), vec![s.me]);

    // Renaming it leaves the account as it is; null turns it off again.
    let path = format!("/connectors/{}", s.id);
    let (_, body) = call(
        &s.admin,
        Method::PATCH,
        &path,
        Some(json!({"name": "Shed"})),
    )
    .await;
    assert_eq!(
        (&body["name"], &body["slices_owner_id"]),
        (&json!("Shed"), &json!(s.me))
    );
    let (_, body) = s.choose(Value::Null).await;
    assert_eq!(body["slices_owner_id"], Value::Null);
    let (status, _) = s.pass_on(sliced("Fox", "1", now())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn only_a_paired_connectors_key_passes_one_on() {
    let s = setup().await;
    s.choose(json!(s.me)).await;
    let slice = sliced("Dragon", "12.5", now());
    let unknown = rollcall::auth::new_connector_key();
    let token = rollcall::auth::new_secret();
    let hash = rollcall::auth::hash_secret(&token);
    rollcall::repo::accounts::create_token(&s.st.pool, s.me, "mine", &hash)
        .await
        .unwrap();
    for wrong in [&unknown, &token] {
        let (status, _, _) = with_key(&s.nobody, wrong, slice.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // A signed-in admin isn't a connector either.
    let (status, _) = call(
        &s.admin,
        Method::POST,
        "/connector/slice",
        Some(slice.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // The key does nothing else for prints: it reads none and sends none
    // the usual way.
    for method in [Method::GET, Method::POST] {
        let bearer = (header::AUTHORIZATION, format!("Bearer {}", s.key));
        let (status, _, _) = send(&s.nobody, method, "/prints", None, Some(bearer)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // Enough wrong keys and the address waits, but the right key doesn't.
    let mut last = StatusCode::OK;
    for _ in 0..6 {
        (last, _, _) = with_key(&s.nobody, &unknown, slice.clone()).await;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(s.pass_on(slice).await.0, StatusCode::CREATED);

    // Removed: its key is no one's.
    let path = format!("/connectors/{}", s.id);
    call(&s.admin, Method::DELETE, &path, None).await;
    let (status, _) = s.pass_on(sliced("Fox", "1", now())).await;
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::TOO_MANY_REQUESTS,
        "{status}"
    );
    assert_eq!(names(&s.prints(&s.admin).await), ["Dragon"]);
}

#[tokio::test]
async fn the_account_has_to_be_one_that_may_use_connectors() {
    let s = setup().await;
    let (mel, mel_id) = as_user_in(s.st.clone(), "mel").await;
    let role = |role: &'static str| {
        let (admin, path) = (s.admin.clone(), format!("/users/{mel_id}"));
        async move {
            let (status, body) =
                call(&admin, Method::PUT, &path, Some(json!({ "role": role }))).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    let local = |on: bool| {
        let pool = s.st.pool.clone();
        async move {
            pool.run(q("UPDATE app_settings SET local_network_for_all = $1").bind(on))
                .await
                .unwrap();
        }
    };
    role("viewer").await;
    let (status, body) = s.choose(json!(mel_id)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = s.choose(json!(Uuid::new_v4())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    role("member").await;
    local(true).await;
    assert_eq!(s.choose(json!(mel_id)).await.0, StatusCode::OK);
    let (status, body) = s.pass_on(sliced("Dragon", "12.5", now())).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // Mel's, and nobody else's.
    assert_eq!(names(&s.prints(&mel).await), ["Dragon"]);
    assert!(s.prints(&s.admin).await.is_empty());
    // Mel sees it's theirs; another member doesn't see whose.
    let (kim, _) = as_user_in(s.st.clone(), "kim").await;
    let (_, seen) = call(&mel, Method::GET, "/connectors", None).await;
    assert_eq!(seen[0]["slices_owner_id"], json!(mel_id));
    let (_, seen) = call(&kim, Method::GET, "/connectors", None).await;
    assert_eq!(seen[0]["slices_owner_id"], Value::Null);
    let path = format!("/connectors/{}", s.id);
    let theirs = Some(json!({ "slices_owner_id": mel_id }));
    let (status, _) = call(&mel, Method::PATCH, &path, theirs).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // May not any more: looked at for each slice.
    local(false).await;
    let (status, body) = s.pass_on(sliced("Fox", "1", now())).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::FORBIDDEN, &json!("slices_off"))
    );
    local(true).await;
    role("viewer").await;
    assert_eq!(
        s.pass_on(sliced("Fox", "1", now())).await.0,
        StatusCode::FORBIDDEN
    );
    // Gone: nobody is chosen any more.
    role("member").await;
    let user = format!("/users/{mel_id}");
    let (status, body) = call(&s.admin, Method::DELETE, &user, None).await;
    assert!(status.is_success(), "{status} {body}");
    let (_, seen) = call(&s.admin, Method::GET, "/connectors", None).await;
    assert_eq!(seen[0]["slices_owner_id"], Value::Null);
}

#[tokio::test]
async fn one_sent_again_is_logged_once() {
    let s = setup().await;
    s.choose(json!(s.me)).await;
    let slice = sliced("Dragon", "12.5", now() - Duration::hours(3));
    // Both at once, and again once the answer was lost.
    let (a, b) = tokio::join!(s.pass_on(slice.clone()), s.pass_on(slice.clone()));
    assert!(a.0.is_success() && b.0.is_success(), "{a:?} {b:?}");
    assert_eq!(s.pass_on(slice.clone()).await.0, StatusCode::OK);
    let prints = s.prints(&s.admin).await;
    assert_eq!(names(&prints), ["Dragon"]);
    // Also once it was removed here.
    let path = format!("/prints/{}", prints[0]["id"].as_str().unwrap());
    call(&s.admin, Method::DELETE, &path, None).await;
    assert_eq!(s.pass_on(slice).await.0, StatusCode::OK);
    assert!(s.prints(&s.admin).await.is_empty());
}

#[tokio::test]
async fn a_late_slice_counts_from_when_it_was_sliced() {
    let s = setup().await;
    s.choose(json!(s.me)).await;
    let ago = |h| now() - Duration::hours(h);
    let close = |a: DateTime<Utc>, b: DateTime<Utc>| (a - b).abs() < Duration::minutes(1);

    s.pass_on(sliced("Dragon", "12.5", ago(5))).await;
    let prints = s.prints(&s.admin).await;
    assert!(close(at(&prints[0]), ago(5)), "{}", prints[0]["created_at"]);
    // A newer one takes its place, and an older one that comes after is
    // passed over.
    assert_eq!(
        s.pass_on(sliced("Dragon", "13", ago(3))).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        s.pass_on(sliced("Dragon", "14", ago(4))).await.0,
        StatusCode::OK
    );
    let prints = s.prints(&s.admin).await;
    assert_eq!(names(&prints), ["Dragon"]);
    assert!(close(at(&prints[0]), ago(3)), "{}", prints[0]["created_at"]);

    // A clock that is wrong: never in the future, nor long ago.
    s.pass_on(sliced("Ahead", "1", now() + Duration::days(40)))
        .await;
    s.pass_on(sliced("Behind", "1", now() - Duration::days(40)))
        .await;
    let prints = s.prints(&s.admin).await;
    assert_eq!(names(&prints), ["Ahead", "Dragon", "Behind"]);
    assert!(at(&prints[0]) <= now());
    assert!(close(at(&prints[2]), ago(24)));
}

#[tokio::test]
async fn what_isnt_a_slice_is_refused() {
    let s = setup().await;
    s.choose(json!(s.me)).await;
    let with = |gcode: String| {
        let mut slice = sliced("Dragon", "1", now());
        slice["gcode"] = json!(gcode);
        slice
    };
    for bad in [json!({}), json!([]), with("G1 X1\n".into())] {
        assert_eq!(s.pass_on(bad).await.0, StatusCode::BAD_REQUEST);
    }
    let fits = orca_gcode(&[("Generic PLA", "1")]);
    let max = 64 * 1024;
    let padded = |to: usize| with(format!("{fits}{}", ";".repeat(to - fits.len())));
    assert_eq!(s.pass_on(padded(max)).await.0, StatusCode::CREATED);
    for over in [max + 1, 10 * max] {
        assert_eq!(
            s.pass_on(padded(over)).await.0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}

#[tokio::test]
async fn a_connector_may_only_send_so_many() {
    let s = setup().await;
    // Refused ones count too.
    for _ in 0..60 {
        let (status, _) = s.pass_on(json!({})).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, headers, _) = with_key(&s.nobody, &s.key, json!({})).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(header::RETRY_AFTER));
}
