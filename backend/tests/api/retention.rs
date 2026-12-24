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

/// A reading put in after a clean-up ran, at `at` (the clock the API would
/// have stamped it with), measured at `measured`.
async fn add_reading_later(pool: &Db, of: &Of, measured: DateTime<Utc>, at: DateTime<Utc>) -> Uuid {
    let id = add_reading(pool, of, measured).await;
    pool.run(
        q("UPDATE humidity_readings SET created_at = $1 WHERE id = $2")
            .bind(at)
            .bind(id),
    )
    .await
    .unwrap();
    id
}

/// After a first clean-up, the next one reads only what's new since: the
/// readings that have grown older than the limit, and ones put in since
/// with an older time. What it keeps is what thinning everything again
/// would keep, and a run with nothing new reads and changes nothing.
#[tokio::test]
async fn a_later_clean_up_reads_only_what_is_new() {
    let (pool, admin, _, _) = admin_and_member().await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    let at = |m, d, h| Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap();
    let spool = Of::Spool(add_spool(&admin).await);
    let place = Of::Location(add_location(&admin, "Dry box").await);

    // The first run's limit is 16 May at noon.
    add_reading(&pool, &spool, at(4, 1, 8)).await;
    let apr_1 = add_reading(&pool, &spool, at(4, 1, 20)).await;
    let apr_2 = add_reading(&pool, &spool, at(4, 2, 10)).await;
    add_reading(&pool, &spool, at(5, 16, 1)).await;
    let may_16_early = add_reading(&pool, &spool, at(5, 16, 11)).await;
    let may_16_late = add_reading(&pool, &spool, at(5, 16, 13)).await;
    let may_20_early = add_reading(&pool, &place, at(5, 20, 8)).await;
    let may_20_late = add_reading(&pool, &place, at(5, 20, 9)).await;
    let june = add_reading(&pool, &place, at(6, 10, 9)).await;

    let first = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(first.humidity, 2);
    let kept = sorted(vec![
        apr_1,
        apr_2,
        may_16_early,
        may_16_late,
        may_20_early,
        may_20_late,
        june,
    ]);
    assert_eq!(ids(&pool, "humidity_readings").await, kept);

    // Nothing new: nothing read, nothing changed.
    let again = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!((again.humidity, again.humidity_read), (0, 0));
    assert_eq!(ids(&pool, "humidity_readings").await, kept);

    // A reading of 1 April put in after the first run, and a week later.
    let week = noon() + Duration::days(7);
    let apr_1_later =
        add_reading_later(&pool, &spool, at(4, 1, 22), noon() + Duration::hours(1)).await;
    let done = retention::clean_up(&pool, week).await.unwrap();
    // 1 April: the reading put in later is its last. 16 May, cut by the
    // first limit, and 20 May are past the new one, 23 May at noon.
    let kept = sorted(vec![apr_1_later, apr_2, may_16_late, may_20_late, june]);
    assert_eq!(ids(&pool, "humidity_readings").await, kept);
    assert_eq!(done.humidity, 3);
    // Only the days with something new: 1 April, 16 May and 20 May, two
    // readings each, found from the four new ones. 2 April isn't read.
    assert_eq!(done.humidity_read, 4 + 6);

    let again = retention::clean_up(&pool, week).await.unwrap();
    assert_eq!((again.humidity, again.humidity_read), (0, 0));
    // Thinning everything again, as if it had never run, keeps the same.
    pool.run(q(
        "UPDATE app_settings SET humidity_thinned_before = NULL, humidity_thinned_at = NULL",
    ))
    .await
    .unwrap();
    let full = retention::clean_up(&pool, week).await.unwrap();
    assert_eq!(full.humidity, 0);
    assert_eq!(ids(&pool, "humidity_readings").await, kept);
}

/// The clean-up waits while a backup or a restore is running, so it never
/// deletes rows a restore is putting back.
#[tokio::test]
async fn the_clean_up_waits_for_a_restore() {
    let (pool, admin, _, _) = admin_and_member().await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    let spool = Of::Spool(add_spool(&admin).await);
    let old = noon() - Duration::days(100);
    add_reading(&pool, &spool, old).await;
    add_reading(&pool, &spool, old + Duration::hours(1)).await;

    let restoring = rollcall::backup::exclusive().await;
    let run = tokio::spawn({
        let pool = pool.clone();
        async move { retention::clean_up(&pool, noon()).await.unwrap() }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!run.is_finished());
    assert_eq!(ids(&pool, "humidity_readings").await.len(), 2);
    drop(restoring);
    let done = run.await.unwrap();
    assert_eq!(done.humidity, 1);
}

/// Merging spools moves one's readings onto the other, on days already
/// thinned: the next clean-up thins those days again, to one reading each.
#[tokio::test]
async fn a_clean_up_after_a_merge_thins_the_merged_readings() {
    let (pool, admin, _, _) = admin_and_member().await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    let at = |m, d, h| Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap();
    let (a, b) = (add_spool(&admin).await, add_spool(&admin).await);
    add_reading(&pool, &Of::Spool(a), at(4, 1, 8)).await;
    add_reading(&pool, &Of::Spool(b), at(4, 1, 9)).await;
    let last = add_reading(&pool, &Of::Spool(b), at(4, 1, 20)).await;
    let first = retention::clean_up(&pool, noon()).await.unwrap();
    assert_eq!(first.humidity, 1);

    let (status, m) = call(
        &admin,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    let done = retention::clean_up(&pool, noon() + Duration::days(1))
        .await
        .unwrap();
    assert_eq!(done.humidity, 1);
    assert_eq!(ids(&pool, "humidity_readings").await, vec![last]);
}

/// A merge that lands while a clean-up is thinning: the clean-up doesn't
/// save its mark over the merge's reset, so the next one still goes
/// through every reading.
#[tokio::test]
async fn a_merge_during_a_clean_up_keeps_its_reset() {
    let (pool, admin, _, _) = admin_and_member().await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    let at = |m, d, h| Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap();
    let (a, b) = (add_spool(&admin).await, add_spool(&admin).await);
    add_reading(&pool, &Of::Spool(a), at(4, 1, 8)).await;
    add_reading(&pool, &Of::Spool(b), at(4, 1, 9)).await;
    let last = add_reading(&pool, &Of::Spool(b), at(4, 1, 20)).await;
    retention::clean_up(&pool, noon()).await.unwrap();
    // What a clean-up starting now reads as its mark.
    let (seen,): (Option<DateTime<Utc>>,) = pool
        .one(q("SELECT humidity_thinned_at FROM app_settings"))
        .await
        .unwrap();
    assert!(seen.is_some());

    let (status, m) = call(
        &admin,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    // The clean-up ends after the merge and goes to save its mark.
    let later = noon() + Duration::days(1);
    let saved = retention::save_thinning_mark(&pool, seen, later, later)
        .await
        .unwrap();
    assert!(!saved);

    // Again for a run that read the forgotten mark: a second merge while
    // it runs isn't saved over either.
    let c = add_spool(&admin).await;
    add_reading(&pool, &Of::Spool(c), at(4, 1, 10)).await;
    let (before, seen): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = pool
        .one(q(
            "SELECT humidity_thinned_before, humidity_thinned_at FROM app_settings",
        ))
        .await
        .unwrap();
    assert_eq!(before, None);
    let (status, m) = call(
        &admin,
        Method::POST,
        &format!("/spools/{a}/merge"),
        Some(json!({ "spool_ids": [c] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    let saved = retention::save_thinning_mark(&pool, seen, later, later)
        .await
        .unwrap();
    assert!(!saved);

    let done = retention::clean_up(&pool, noon() + Duration::days(2))
        .await
        .unwrap();
    assert_eq!(done.humidity, 2);
    assert_eq!(ids(&pool, "humidity_readings").await, vec![last]);
}

/// A reading put in with an old time, while the limit is longer than it
/// was, is thinned once the limit passes its day, however many runs
/// came between.
#[tokio::test]
async fn a_reading_put_in_after_the_limit_grew_is_thinned_later() {
    let (pool, admin, _, _) = admin_and_member().await;
    let spool = Of::Spool(add_spool(&admin).await);
    let t = noon();
    let day = t - Duration::days(100);
    add_reading(&pool, &spool, day).await;
    keep(&admin, json!({ "humidity_full_days": 30 })).await;
    retention::clean_up(&pool, t).await.unwrap();

    keep(&admin, json!({ "humidity_full_days": 200 })).await;
    retention::clean_up(&pool, t + Duration::days(1))
        .await
        .unwrap();
    let later = add_reading_later(
        &pool,
        &spool,
        day + Duration::hours(2),
        t + Duration::days(2),
    )
    .await;
    retention::clean_up(&pool, t + Duration::days(3))
        .await
        .unwrap();
    assert_eq!(ids(&pool, "humidity_readings").await.len(), 2);

    let done = retention::clean_up(&pool, t + Duration::days(150))
        .await
        .unwrap();
    assert_eq!(done.humidity, 1);
    assert_eq!(ids(&pool, "humidity_readings").await, vec![later]);
}
