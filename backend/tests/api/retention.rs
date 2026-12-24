//! Settings › Data kept: how long activity and full humidity history are
//! kept, and the daily clean-up that applies them.

use super::*;
use chrono::{DateTime, Duration, TimeZone, Utc};
use rollcall::db::q;
use rollcall::repo::retention;
use uuid::Uuid;

/// The API as an admin and as a member, on one database.
async fn admin_and_member() -> (Db, Router, Router, Uuid) {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (admin, id) = as_user_in(st.clone(), "ada").await;
    let (member, _) = as_user_in(st, "max").await;
    (pool, admin, member, id.parse().unwrap())
}

/// The clock the clean-up runs at in these tests.
fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap()
}

async fn add_spool(app: &Router) -> Uuid {
    let (status, s) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "000", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().parse().unwrap()
}

async fn add_location(app: &Router, name: &str) -> Uuid {
    let (status, l) = call(
        app,
        Method::POST,
        "/locations",
        Some(json!({ "name": name, "kind": "dry_box" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{l}");
    l["id"].as_str().unwrap().parse().unwrap()
}

async fn add_activity(
    pool: &Db,
    owner: Uuid,
    spool: Option<Uuid>,
    detail: &str,
    at: DateTime<Utc>,
) -> Uuid {
    let id = Uuid::now_v7();
    pool.run(
        q(
            "INSERT INTO activity (id, owner_id, spool_id, action, subject, detail, created_at) \
           VALUES ($1, $2, $3, 'changed', 'Black PETG', $4, $5)",
        )
        .bind(id)
        .bind(owner)
        .bind(spool)
        .bind(detail)
        .bind(at),
    )
    .await
    .unwrap();
    id
}

enum Of {
    Spool(Uuid),
    Location(Uuid),
}

async fn add_reading(pool: &Db, of: &Of, at: DateTime<Utc>) -> Uuid {
    let id = Uuid::now_v7();
    let (spool, location) = match of {
        Of::Spool(s) => (Some(*s), None),
        Of::Location(l) => (None, Some(*l)),
    };
    pool.run(
        q("INSERT INTO humidity_readings (id, spool_id, location_id, measured_at, humidity_pct, created_at) \
           VALUES ($1, $2, $3, $4, $5, $4)")
        .bind(id)
        .bind(spool)
        .bind(location)
        .bind(at)
        .bind(rust_decimal::Decimal::from(20)),
    )
    .await
    .unwrap();
    id
}

async fn ids(pool: &Db, table: &str) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = pool
        .all::<(Uuid,)>(q(format!("SELECT id FROM {table}")))
        .await
        .unwrap()
        .into_iter()
        .map(|(id,)| id)
        .collect();
    ids.sort();
    ids
}

fn sorted(mut v: Vec<Uuid>) -> Vec<Uuid> {
    v.sort();
    v
}

async fn keep(admin: &Router, body: Value) {
    let (status, b) = call(admin, Method::PUT, "/admin/retention", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{b}");
}

#[tokio::test]
async fn only_admins_see_or_change_retention() {
    let (_, _, member, _) = admin_and_member().await;
    for (method, body) in [
        (Method::GET, None),
        (Method::PUT, Some(json!({ "activity_keep_days": 365 }))),
    ] {
        let (status, _) = call(&member, method.clone(), "/admin/retention", body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method}");
    }
}

#[tokio::test]
async fn retention_keeps_everything_until_an_admin_picks_a_limit() {
    let (_, admin, _, _) = admin_and_member().await;
    let (status, body) = call(&admin, Method::GET, "/admin/retention", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["activity_keep_days"], Value::Null);
    assert_eq!(body["humidity_full_days"], Value::Null);

    // A PUT changes only what it names.
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/retention",
        Some(json!({ "activity_keep_days": 365 })),
    )
    .await;
    assert_eq!(body["activity_keep_days"], 365);
    assert_eq!(body["humidity_full_days"], Value::Null);
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/retention",
        Some(json!({ "humidity_full_days": 90 })),
    )
    .await;
    assert_eq!(body["activity_keep_days"], 365);
    assert_eq!(body["humidity_full_days"], 90);
    let (_, body) = call(&admin, Method::GET, "/admin/retention", None).await;
    assert_eq!(body["activity_keep_days"], 365);
    assert_eq!(body["humidity_full_days"], 90);

    // Null goes back to keeping everything.
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/retention",
        Some(json!({ "activity_keep_days": null })),
    )
    .await;
    assert_eq!(body["activity_keep_days"], Value::Null);
    assert_eq!(body["humidity_full_days"], 90);

    for days in [0, -1, 36501] {
        let (status, body) = call(
            &admin,
            Method::PUT,
            "/admin/retention",
            Some(json!({ "activity_keep_days": days })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{days}: {body}");
    }
}

#[tokio::test]
async fn the_clean_up_deletes_nothing_by_default() {
    let (pool, admin, _, me) = admin_and_member().await;
    let spool = add_spool(&admin).await;
    let place = add_location(&admin, "Dry box").await;
    add_activity(
        &pool,
        me,
        Some(spool),
        "details",
        noon() - Duration::days(4000),
    )
    .await;
    add_activity(&pool, me, None, "details", noon() - Duration::days(4000)).await;
    add_reading(&pool, &Of::Spool(spool), noon() - Duration::days(4000)).await;
    add_reading(&pool, &Of::Spool(spool), noon() - Duration::days(4000)).await;
    add_reading(&pool, &Of::Location(place), noon() - Duration::days(4000)).await;
    add_reading(&pool, &Of::Location(place), noon() - Duration::days(4000)).await;
    let activity = ids(&pool, "activity").await;
    let readings = ids(&pool, "humidity_readings").await;

    let done = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!((done.activity, done.humidity), (0, 0));
    assert_eq!(ids(&pool, "activity").await, activity);
    assert_eq!(ids(&pool, "humidity_readings").await, readings);
}

#[tokio::test]
async fn the_clean_up_keeps_each_spools_newest_entry_and_when_drying_began() {
    let (pool, admin, _, me) = admin_and_member().await;
    let old = |days: i64| noon() - Duration::days(days);
    let (a, b, c, d) = (
        add_spool(&admin).await,
        add_spool(&admin).await,
        add_spool(&admin).await,
        add_spool(&admin).await,
    );
    pool.run(q("DELETE FROM activity")).await.unwrap();
    pool.run(q("UPDATE spools SET status = 'drying' WHERE id = $1").bind(c))
        .await
        .unwrap();
    keep(&admin, json!({ "activity_keep_days": 90 })).await;

    // A: only old entries. The newest stays.
    add_activity(&pool, me, Some(a), "details", old(400)).await;
    let a_newest = add_activity(&pool, me, Some(a), "details", old(300)).await;
    // B: an old entry and a recent one. The old one goes.
    add_activity(&pool, me, Some(b), "details", old(400)).await;
    let b_recent = add_activity(&pool, me, Some(b), "details", old(10)).await;
    // C is drying: the entry that says when drying began stays, though a
    // newer one is kept anyway; an older drying spell goes.
    add_activity(&pool, me, Some(c), "active → drying", old(600)).await;
    add_activity(&pool, me, Some(c), "drying → active", old(500)).await;
    let c_drying = add_activity(&pool, me, Some(c), "active → drying, 900 g left", old(400)).await;
    add_activity(&pool, me, Some(c), "details", old(300)).await;
    let c_recent = add_activity(&pool, me, Some(c), "details", old(5)).await;
    // D isn't drying now, so its old drying entry is no exception.
    add_activity(&pool, me, Some(d), "active → drying", old(400)).await;
    let d_recent = add_activity(&pool, me, Some(d), "drying → active", old(20)).await;
    // Entries of a spool that's gone, and of no spool.
    add_activity(&pool, me, None, "details", old(400)).await;
    let none_recent = add_activity(&pool, me, None, "details", old(89)).await;

    let done = retention::clean_up(&pool, noon()).await.unwrap();
    let kept = sorted(vec![
        a_newest,
        b_recent,
        c_drying,
        c_recent,
        d_recent,
        none_recent,
    ]);
    assert_eq!(ids(&pool, "activity").await, kept);
    assert_eq!(done.activity, 7);
    assert_eq!(done.humidity, 0);

    // Another run finds nothing more.
    let again = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(again.activity, 0);
    assert_eq!(ids(&pool, "activity").await, kept);
}

#[tokio::test]
async fn the_clean_up_thins_old_humidity_readings_to_one_a_day() {
    let (pool, admin, _, _) = admin_and_member().await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    let at = |y, m, d, h| Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap();
    let spool = Of::Spool(add_spool(&admin).await);
    let only_old = Of::Spool(add_spool(&admin).await);
    let place = Of::Location(add_location(&admin, "Dry box").await);
    let lone = Of::Location(add_location(&admin, "AMS").await);
    let mut kept = Vec::new();

    // A spool: two old days and recent readings. The limit is 16 May at noon.
    add_reading(&pool, &spool, at(2026, 4, 1, 8)).await;
    add_reading(&pool, &spool, at(2026, 4, 1, 12)).await;
    kept.push(add_reading(&pool, &spool, at(2026, 4, 1, 20)).await);
    kept.push(add_reading(&pool, &spool, at(2026, 4, 2, 10)).await);
    add_reading(&pool, &spool, at(2026, 5, 16, 1)).await;
    kept.push(add_reading(&pool, &spool, at(2026, 5, 16, 11)).await);
    // Newer than the limit, even on the same day: all kept.
    kept.push(add_reading(&pool, &spool, at(2026, 5, 16, 13)).await);
    kept.push(add_reading(&pool, &spool, at(2026, 6, 10, 1)).await);
    kept.push(add_reading(&pool, &spool, at(2026, 6, 10, 2)).await);
    kept.push(add_reading(&pool, &spool, at(2026, 6, 10, 3)).await);
    // A spool with only old readings keeps one a day, its newest too.
    add_reading(&pool, &only_old, at(2025, 12, 30, 9)).await;
    kept.push(add_reading(&pool, &only_old, at(2025, 12, 30, 23)).await);
    add_reading(&pool, &only_old, at(2025, 12, 31, 0)).await;
    kept.push(add_reading(&pool, &only_old, at(2025, 12, 31, 18)).await);
    // A location the same way, on the same days as the spool.
    add_reading(&pool, &place, at(2026, 4, 1, 9)).await;
    kept.push(add_reading(&pool, &place, at(2026, 4, 1, 10)).await);
    kept.push(add_reading(&pool, &place, at(2026, 6, 1, 10)).await);
    kept.push(add_reading(&pool, &place, at(2026, 6, 1, 11)).await);
    // A location whose only readings are on one old day keeps its newest.
    add_reading(&pool, &lone, at(2025, 1, 5, 1)).await;
    add_reading(&pool, &lone, at(2025, 1, 5, 2)).await;
    kept.push(add_reading(&pool, &lone, at(2025, 1, 5, 3)).await);

    let done = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(ids(&pool, "humidity_readings").await, sorted(kept.clone()));
    assert_eq!(done.humidity, 8);
    assert_eq!(done.activity, 0);

    let again = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(again.humidity, 0);
    assert_eq!(ids(&pool, "humidity_readings").await, sorted(kept));
}

#[tokio::test]
async fn the_clean_up_works_through_more_rows_than_one_batch() {
    let (pool, admin, _, me) = admin_and_member().await;
    keep(
        &admin,
        json!({ "activity_keep_days": 30, "humidity_full_days": 30 }),
    )
    .await;
    let spool = add_spool(&admin).await;
    let place = Of::Location(add_location(&admin, "Dry box").await);
    pool.run(q("DELETE FROM activity")).await.unwrap();
    let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    // A reading every five minutes for three days, and an entry for each.
    let mut newest_entry = None;
    let mut last_of_day = Vec::new();
    for i in 0..(3 * 24 * 12) {
        let at = start + Duration::minutes(5 * i);
        let reading = add_reading(&pool, &place, at).await;
        if i % (24 * 12) == 24 * 12 - 1 {
            last_of_day.push(reading);
        }
        newest_entry = Some(add_activity(&pool, me, Some(spool), "details", at).await);
    }

    let done = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(ids(&pool, "humidity_readings").await, sorted(last_of_day));
    assert_eq!(ids(&pool, "activity").await, vec![newest_entry.unwrap()]);
    assert_eq!(done.humidity, 3 * 24 * 12 - 3);
    assert_eq!(done.activity, 3 * 24 * 12 - 1);
}
