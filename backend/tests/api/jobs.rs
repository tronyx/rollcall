//! Background jobs.

use super::*;

/// A job is its account's: it reports how far it is, ends once, can be
/// stopped, and one of a kind runs at a time.
#[tokio::test]
async fn background_jobs_report_and_end() {
    use rollcall::jobs;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (alice, alice_id) = as_user_in(st.clone(), "alice").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    let alice_id: uuid::Uuid = alice_id.parse().unwrap();
    let bob_id: uuid::Uuid = bob_id.parse().unwrap();
    // Bob is a member: he sees his own jobs only.
    call(
        &alice,
        Method::PUT,
        &format!("/users/{bob_id}"),
        Some(json!({ "role": "member" })),
    )
    .await;
    let mut events = open_events(&alice).await;

    // Work that waits to be told to go on, so the test sees it running.
    let go = Arc::new(tokio::sync::Notify::new());
    let wait = go.clone();
    let job = jobs::start(
        &pool,
        &st.events,
        alice_id,
        "test_work",
        &["models"],
        move |progress| async move {
            progress.phase("Counting", 4);
            progress.at(1, 4);
            wait.notified().await;
            progress.at(4, 4);
            progress.say("Counted");
            Ok(json!({ "counted": 4 }))
        },
    )
    .await
    .unwrap();
    assert_eq!(job.state, "running");
    let id = job.id;

    // How far it is shows while it runs, and is announced.
    let mut seen = Value::Null;
    for _ in 0..200 {
        let (_, j) = call(&alice, Method::GET, &format!("/jobs/{id}"), None).await;
        if j["total"] == 4 {
            seen = j;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(seen["state"], "running", "{seen}");
    assert_eq!(
        (&seen["done"], &seen["message"]),
        (&json!(1), &json!("Counting"))
    );
    assert_eq!(seen["result"], Value::Null);
    let change = next_change(&mut events).await.expect("told about the job");
    assert_eq!(change["topic"], "jobs");

    // One of a kind at a time for an account; another account's is its own.
    let again = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        Ok(Value::Null)
    })
    .await;
    assert!(
        matches!(&again, Err(rollcall::error::AppError::Conflict(m)) if m.contains("already running")),
        "{again:?}"
    );
    let theirs = jobs::start(&pool, &st.events, bob_id, "test_work", &[], |_| async {
        Ok(json!("bob's"))
    })
    .await
    .unwrap();
    let theirs = job_done(&bob, &json!({ "id": theirs.id })).await;
    assert_eq!(theirs["result"], "bob's");

    // It ends once, with what it made, and says what it changed.
    go.notify_one();
    let done = job_done(&alice, &json!({ "id": id })).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["result"], json!({ "counted": 4 }));
    assert_eq!((&done["done"], &done["total"]), (&json!(4), &json!(4)));
    assert_eq!(done["message"], "Counted");
    assert!(done["finished_at"].is_string());
    let mut topics = Vec::new();
    while let Some(c) = next_change(&mut events).await {
        topics.push(c["topic"].as_str().unwrap().to_string());
    }
    assert!(topics.contains(&"models".to_string()), "{topics:?}");

    // The list is the account's own; an admin can ask for everyone's.
    let (_, mine) = call(&alice, Method::GET, "/jobs", None).await;
    assert_eq!(mine.as_array().unwrap().len(), 1, "{mine}");
    assert_eq!(mine[0]["id"], id.to_string());
    let (_, all) = call(&alice, Method::GET, "/jobs?all=true", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let (_, bobs) = call(&bob, Method::GET, "/jobs?all=true", None).await;
    assert_eq!(
        bobs.as_array().unwrap().len(),
        1,
        "a member's own only: {bobs}"
    );
    assert_eq!(bobs[0]["owner_id"], bob_id.to_string());
    let (_, none) = call(&alice, Method::GET, "/jobs?kind=backup", None).await;
    assert_eq!(none, json!([]));
    // Someone else's job isn't there for a member, and is for an admin.
    let (status, _) = call(&bob, Method::GET, &format!("/jobs/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&bob, Method::POST, &format!("/jobs/{id}/cancel"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &alice,
        Method::GET,
        &format!("/jobs/{}", theirs["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Now that the first ended, another of its kind starts.
    let next = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        Err(rollcall::error::AppError::BadRequest("no folder".into()))
    })
    .await
    .unwrap();
    let failed = job_done(&alice, &json!({ "id": next.id })).await;
    assert_eq!(
        (&failed["state"], &failed["error"]),
        (&json!("failed"), &json!("no folder"))
    );

    // Cancelling stops the work at its next safe place.
    let stoppable = jobs::start(
        &pool,
        &st.events,
        alice_id,
        "test_work",
        &[],
        |p| async move {
            loop {
                p.check()?;
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        },
    )
    .await
    .unwrap();
    let (status, asked) = call(
        &alice,
        Method::POST,
        &format!("/jobs/{}/cancel", stoppable.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{asked}");
    let stopped = job_done(&alice, &json!({ "id": stoppable.id })).await;
    assert_eq!(stopped["state"], "cancelled", "{stopped}");
    // Asking again, of a job that ended, changes nothing.
    let (status, same) = call(
        &alice,
        Method::POST,
        &format!("/jobs/{}/cancel", stoppable.id),
        None,
    )
    .await;
    assert_eq!(
        (status, &same["state"]),
        (StatusCode::OK, &json!("cancelled"))
    );

    // Work that panics ends as failed rather than running for good.
    let broken = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        if true {
            panic!("a bug in the work");
        }
        Ok(Value::Null)
    })
    .await
    .unwrap();
    let broken = job_done(&alice, &json!({ "id": broken.id })).await;
    assert_eq!(broken["state"], "failed");
    assert!(
        !broken["error"].as_str().unwrap().contains("a bug"),
        "{broken}"
    );

    // A view-only account reads its jobs and starts or stops none.
    call(
        &alice,
        Method::PUT,
        &format!("/users/{bob_id}"),
        Some(json!({ "role": "viewer" })),
    )
    .await;
    let (status, _) = call(&bob, Method::GET, "/jobs", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/jobs/{}/cancel", theirs["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// The server stopping cuts a job off, and it says so afterwards: at once
/// when the server shut down in order, at the next start when it didn't.
#[tokio::test]
async fn jobs_cut_off_by_a_stop_say_so() {
    use rollcall::db::q;
    use rollcall::jobs;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();

    let job = jobs::start(&pool, &st.events, me, "test_stop", &[], |_| async {
        std::future::pending::<()>().await;
        Ok(Value::Null)
    })
    .await
    .unwrap();
    st.events.close();
    let cut = job_done(&app, &json!({ "id": job.id })).await;
    assert_eq!(cut["state"], "interrupted", "{cut}");
    assert!(cut["error"].as_str().unwrap().contains("stopped"), "{cut}");

    // One the server never got to end (it was killed) is still `running`
    // in the table when Rollcall starts again.
    let lost = rollcall::db::new_id();
    let at = rollcall::db::now();
    pool.run(
        q(
            "INSERT INTO jobs (id, owner_id, kind, state, done, total, created_at, updated_at) \
           VALUES ($1, $2, 'library_scan', 'running', 3, 9, $3, $4)",
        )
        .bind(lost)
        .bind(me)
        .bind(at)
        .bind(at),
    )
    .await
    .unwrap();
    jobs::recover(&pool).await;
    let (_, j) = call(&app, Method::GET, &format!("/jobs/{lost}"), None).await;
    assert_eq!(j["state"], "interrupted", "{j}");
    assert_eq!((&j["done"], &j["total"]), (&json!(3), &json!(9)));
    assert!(j["finished_at"].is_string());
    // And a scan can be started again afterwards: nothing holds its place.
    let (status, e) = call(&app, Method::POST, "/models/scan", None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "no library folder here: {e}"
    );
}
