//! A spool that ran out partway through a print: one filament split between
//! the spool that ran out and the one that finished it, and undone again.

use super::*;

/// The API with an old spool (nearly used up) and a full new one of the
/// same filament, both open.
struct Shop {
    app: Router,
    pool: rollcall::db::Db,
    old: String,
    new: String,
}

const PRESET: &str = "Generic PETG @System";

async fn shop(old_g: f64) -> Shop {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let old = add(&app, old_g, "active").await;
    let new = add(&app, 1000.0, "active").await;
    Shop {
        app,
        pool,
        old,
        new,
    }
}

async fn add(app: &Router, grams: f64, status: &str) -> String {
    let mut body = new_spool("Oak", "#aa8866", grams);
    body["status"] = json!(status);
    let (code, s) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(code, StatusCode::CREATED, "{s}");
    assert_eq!(s["status"], status, "{s}");
    s["id"].as_str().unwrap().to_string()
}

impl Shop {
    async fn get(&self, uri: &str) -> Value {
        let (status, v) = call(&self.app, Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {v}");
        v
    }

    /// What a spool holds, and its status.
    async fn spool(&self, id: &str) -> (f64, String) {
        let s = self.get(&format!("/spools/{id}")).await;
        (
            s["remaining_weight_g"].as_f64().unwrap(),
            s["status"].as_str().unwrap().to_string(),
        )
    }

    async fn print(&self, id: &str) -> Value {
        self.get(&format!("/prints/{id}")).await
    }

    /// A print of one filament that waits for its spool.
    async fn waiting(&self, name: &str, grams: &str) -> String {
        let (status, p) = post_gcode(&self.app, name, &orca_gcode(&[(PRESET, grams)])).await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        assert_eq!(p["slots"][0]["status"], "pending", "{p}");
        p["id"].as_str().unwrap().to_string()
    }

    /// A print of one filament, taken from `spool`.
    async fn logged(&self, name: &str, grams: &str, spool: &str) -> String {
        let id = self.waiting(name, grams).await;
        let (status, p) = call(
            &self.app,
            Method::PUT,
            &format!("/prints/{id}/slots/1"),
            Some(json!({ "spool_id": spool, "remember": false })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{p}");
        id
    }

    async fn split(&self, print: &str, slot: i64, body: Value) -> (StatusCode, Value) {
        let uri = format!("/prints/{print}/slots/{slot}/split");
        call(&self.app, Method::POST, &uri, Some(body)).await
    }

    async fn split_ok(&self, print: &str, slot: i64, body: Value) -> Value {
        let (status, p) = self.split(print, slot, body).await;
        assert_eq!(status, StatusCode::OK, "{p}");
        p
    }

    async fn unsplit(&self, print: &str, slot: i64) -> (StatusCode, Value) {
        let uri = format!("/prints/{print}/slots/{slot}/split");
        call(&self.app, Method::DELETE, &uri, None).await
    }

    async fn unsplit_ok(&self, print: &str, slot: i64) -> Value {
        let (status, p) = self.unsplit(print, slot).await;
        assert_eq!(status, StatusCode::OK, "{p}");
        p
    }

    async fn events(&self, spool: &str) -> Vec<Value> {
        self.get(&format!("/spools/{spool}/weight-events"))
            .await
            .as_array()
            .unwrap()
            .clone()
    }

    fn body(&self, grams: f64) -> Value {
        json!({ "ran_out_spool_id": self.old, "finished_spool_id": self.new, "finished_grams": grams })
    }
}

/// Each filament's (slot, grams, status, split from), in the order shown.
fn parts(p: &Value) -> Vec<(i64, f64, &str, Option<i64>)> {
    p["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["slot"].as_i64().unwrap(),
                s["grams"].as_f64().unwrap(),
                s["status"].as_str().unwrap(),
                s["split_from"].as_i64(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_logged_filament_is_split_and_put_back() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
    let usage = s.get("/stats/usage").await;

    let p = s.split_ok(&id, 1, s.body(8.91)).await;
    assert_eq!(
        parts(&p),
        [(1, 40.61, "logged", None), (2, 8.91, "logged", Some(1))]
    );
    assert_eq!(p["slots"][0]["spool_id"], s.old.as_str());
    assert_eq!(p["slots"][1]["spool_id"], s.new.as_str());
    // The part is the same filament of the print.
    for k in ["profile_name", "filament_type", "color_hex"] {
        assert_eq!(p["slots"][1][k], p["slots"][0][k], "{k}");
    }
    // The old spool is empty; the new one gave only its part.
    assert_eq!(s.spool(&s.old).await, (0.0, "empty".into()));
    assert_eq!(s.spool(&s.new).await, (991.09, "active".into()));
    let e = s.events(&s.old).await;
    assert_eq!(e[0]["kind"], "correction");
    assert_eq!(e[0]["note"], "Ran out during Caddy");
    assert_eq!(e[0]["delta_g"], -59.39);
    assert_eq!(e[1]["kind"], "print");
    assert_eq!(e[1]["delta_g"], -40.61);

    // The print used what it did before; the rest is other use.
    let split = s.get("/stats/usage").await;
    assert_eq!(split["totals"]["grams"], usage["totals"]["grams"]);
    assert_eq!(split["totals"]["prints"], usage["totals"]["prints"]);
    assert_eq!(split["totals"]["costs"], usage["totals"]["costs"]);

    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(parts(&p), [(1, 49.52, "logged", None)]);
    assert_eq!(p["slots"][0]["spool_id"], s.old.as_str());
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
    assert_eq!(s.spool(&s.new).await, (1000.0, "active".into()));
    assert_eq!(s.get("/stats/usage").await, usage);
    // Once.
    let (status, _) = s.unsplit(&id, 2).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // And split again as if never before, this time not emptied.
    let mut body = s.body(8.91);
    body["emptied"] = json!(false);
    s.split_ok(&id, 1, body).await;
    assert_eq!(s.spool(&s.old).await, (59.39, "active".into()));
    s.unsplit_ok(&id, 2).await;
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
}

/// The case the split is for: the print was logged on the spool in the
/// printer when it ended, which is the new one.
#[tokio::test]
async fn a_print_logged_on_the_new_spool_is_split() {
    let s = shop(45.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.new).await;
    assert_eq!(s.spool(&s.new).await.0, 950.48);
    s.split_ok(&id, 1, s.body(8.91)).await;
    assert_eq!(s.spool(&s.old).await, (0.0, "empty".into()));
    assert_eq!(s.spool(&s.new).await, (991.09, "active".into()));
    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(p["slots"][0]["spool_id"], s.new.as_str());
    assert_eq!(s.spool(&s.old).await, (45.0, "active".into()));
    assert_eq!(s.spool(&s.new).await, (950.48, "active".into()));
}

#[tokio::test]
async fn the_parts_always_add_up() {
    let s = shop(900.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    for (asked, new, old) in [
        (8.91, 8.91, 40.61),
        (0.01, 0.01, 49.51),
        (49.51, 49.51, 0.01),
        (8.9136, 8.91, 40.61),
        (16.506_666, 16.51, 33.01),
    ] {
        let p = s.split_ok(&id, 1, s.body(asked)).await;
        let got = parts(&p);
        assert_eq!((got[0].1, got[1].1), (old, new), "{asked}");
        let cents = |g: f64| (g * 100.0).round() as i64;
        assert_eq!(cents(got[0].1) + cents(got[1].1), 4952, "{asked}");
        s.unsplit_ok(&id, 2).await;
    }
    for bad in [0.0, -1.0, 0.004, 49.52, 49.518, 60.0] {
        let (status, e) = s.split(&id, 1, s.body(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    let (status, e) = s
        .split(
            &id,
            1,
            json!({ "finished_spool_id": s.old, "finished_grams": 5 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the same spool twice: {e}");
    // A spool that isn't there: nothing of it happens.
    let gone = uuid::Uuid::new_v4();
    let (status, _) = s
        .split(
            &id,
            1,
            json!({ "finished_spool_id": gone, "finished_grams": 5 }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(parts(&s.print(&id).await), [(1, 49.52, "logged", None)]);
    assert_eq!(s.spool(&s.old).await.0, 850.48);
    let (status, _) = s.split(&id, 7, s.body(5.0)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A filament that waits is split without logging it first. Undone, it
/// waits again, and spools that were sealed are sealed again.
#[tokio::test]
async fn a_waiting_filament_is_split() {
    let s = shop(100.0).await;
    let (a, b) = (
        add(&s.app, 1000.0, "sealed").await,
        add(&s.app, 1000.0, "sealed").await,
    );
    let id = s.waiting("Caddy.gcode", "49.52").await;
    let (status, e) = s
        .split(
            &id,
            1,
            json!({ "finished_spool_id": b, "finished_grams": 9 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "which one ran out? {e}");
    let body = json!({ "ran_out_spool_id": a, "finished_spool_id": b, "finished_grams": 9 });
    let p = s.split_ok(&id, 1, body.clone()).await;
    assert_eq!(
        parts(&p),
        [(1, 40.52, "logged", None), (2, 9.0, "logged", Some(1))]
    );
    assert_eq!(s.spool(&a).await, (0.0, "empty".into()));
    assert_eq!(s.spool(&b).await, (991.0, "active".into()));
    // The preset is remembered, as when a spool is picked for it.
    let profiles = s.get("/slicer-profiles").await;
    assert_eq!(profiles[0]["name"], PRESET, "{profiles}");

    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(parts(&p), [(1, 49.52, "pending", None)]);
    assert_eq!(p["slots"][0]["spool_id"], Value::Null);
    for x in [&a, &b] {
        assert_eq!(s.spool(x).await, (1000.0, "sealed".into()));
        let v = s.get(&format!("/spools/{x}")).await;
        assert_eq!(v["opened_at"], Value::Null, "{v}");
        assert_eq!(v["emptied_at"], Value::Null, "{v}");
    }

    // A spool used for something else since was really opened.
    s.split_ok(&id, 1, body).await;
    let (status, _) = call(
        &s.app,
        Method::POST,
        &format!("/spools/{b}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    s.unsplit_ok(&id, 2).await;
    assert_eq!(s.spool(&a).await, (1000.0, "sealed".into()));
    assert_eq!(s.spool(&b).await, (999.0, "active".into()));
}

#[tokio::test]
async fn what_cant_be_split() {
    let s = shop(100.0).await;
    // Sliced, not printed.
    let (_, slice) = post_slice(&s.app, "Vase", &orca_gcode(&[(PRESET, "20")])).await;
    let slice = slice["id"].as_str().unwrap();
    let (status, e) = s.split(slice, 1, s.body(5.0)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");

    // Without grams, until they are given.
    let id = s.waiting("Caddy.gcode", "49.52").await;
    call(&s.app, Method::POST, &format!("/prints/{id}/slots"), None).await;
    let (status, e) = s.split(&id, 2, s.body(5.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let mut body = s.body(5.0);
    body["grams"] = json!(20);
    let p = s.split_ok(&id, 2, body.clone()).await;
    assert_eq!(p["slots"][1]["grams"], 15.0, "{p}");
    s.unsplit_ok(&id, 3).await;
    assert_eq!(s.print(&id).await["slots"][1]["grams"], 20.0);
    // Grams that aren't what the filament has are a mistake.
    let (status, e) = s.split(&id, 1, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");

    // Skipped.
    let slot = format!("/prints/{id}/slots/1");
    call(&s.app, Method::PUT, &slot, Some(json!({ "skip": true }))).await;
    let (status, e) = s.split(&id, 1, s.body(5.0)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    // A filament that was never split has no split to undo.
    let (status, e) = s.unsplit(&id, 1).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
}

/// The old spool had less left than its part: it goes to 0, and comes back
/// with what it had.
#[tokio::test]
async fn an_old_spool_with_less_left_than_its_part() {
    for before in [30.0, 45.0, 0.0] {
        let s = shop(100.0).await;
        // Whatever a spool is made with, it's brought to `before` here.
        let (_, c) = call(
            &s.app,
            Method::POST,
            &format!("/spools/{}/weight", s.old),
            Some(json!({ "kind": "correction", "delta_g": before - 100.0 })),
        )
        .await;
        let status = c["spool"]["status"].as_str().unwrap().to_string();
        for on in [&s.old, &s.new] {
            let id = s.logged(&format!("Caddy{on}.gcode"), "49.52", on).await;
            let was = (s.spool(&s.old).await, s.spool(&s.new).await);
            let p = s.split_ok(&id, 1, s.body(8.91)).await;
            assert_eq!(p["slots"][0]["grams"], 40.61);
            assert_eq!(s.spool(&s.old).await, (0.0, "empty".into()));
            s.unsplit_ok(&id, 2).await;
            assert_eq!(
                (s.spool(&s.old).await, s.spool(&s.new).await),
                was,
                "{before}, logged on {on}"
            );
            call(&s.app, Method::DELETE, &format!("/prints/{id}"), None).await;
        }
        assert_eq!(s.spool(&s.old).await, (before, status), "{before}");
        assert_eq!(s.spool(&s.new).await, (1000.0, "active".into()));
    }
}

/// Two clicks at once split once, and undo once; the others are told.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_filament_is_split_and_put_back_once() {
    const AT_ONCE: usize = 6;
    let s = shop(100.0).await;
    let logged = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let other = s.waiting("Hook.gcode", "32").await;
    for (id, before) in [
        (&logged, s.spool(&s.old).await),
        (&other, s.spool(&s.old).await),
    ] {
        for round in 1..=3 {
            let uri = format!("/prints/{id}/slots/1/split");
            // Half of them name the spools the other way round, so the
            // locks are asked for in both orders.
            let asks = (0..AT_ONCE)
                .map(|i| {
                    let (a, b) = if i % 2 == 0 {
                        (&s.old, &s.new)
                    } else {
                        (&s.new, &s.old)
                    };
                    let body = json!({ "ran_out_spool_id": a, "finished_spool_id": b,
                                       "finished_grams": 8.91, "emptied": false });
                    (Method::POST, uri.clone(), Some(body))
                })
                .collect();
            let statuses = crate::prints::at_once(&s.app, asks).await;
            let won = statuses.iter().filter(|x| **x == StatusCode::OK).count();
            assert_eq!(won, 1, "round {round}: {statuses:?}");
            let p = s.print(id).await;
            assert_eq!(p["slots"].as_array().unwrap().len(), 2, "{p}");
            let part = p["slots"][1]["slot"].as_i64().unwrap();
            let uri = format!("/prints/{id}/slots/{part}/split");
            let tasks: Vec<_> = (0..AT_ONCE)
                .map(|_| {
                    let (app, uri) = (s.app.clone(), uri.clone());
                    tokio::spawn(async move { call(&app, Method::DELETE, &uri, None).await })
                })
                .collect();
            let mut won = 0;
            for t in tasks {
                let (status, e) = t.await.unwrap();
                match status {
                    StatusCode::OK => won += 1,
                    // Gone before it was looked for, or while it was.
                    StatusCode::NOT_FOUND | StatusCode::CONFLICT => {}
                    _ => panic!("{status}: {e}"),
                }
            }
            assert_eq!(won, 1, "round {round}");
            assert_eq!(s.print(id).await["slots"].as_array().unwrap().len(), 1);
            assert_eq!(s.spool(&s.old).await, before);
        }
    }
}

/// The new spool's part runs out too: split again, and undone last first.
#[tokio::test]
async fn a_part_is_split_again() {
    let s = shop(100.0).await;
    let third = add(&s.app, 1000.0, "active").await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let start = (s.spool(&s.old).await, s.spool(&s.new).await);
    let first = s.split_ok(&id, 1, s.body(8.91)).await;
    let mid = (s.spool(&s.old).await, s.spool(&s.new).await);

    // The part that ran out is split already.
    let (status, e) = s
        .split(
            &id,
            1,
            json!({ "finished_spool_id": third, "finished_grams": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");

    let p = s
        .split_ok(
            &id,
            2,
            json!({ "finished_spool_id": third, "finished_grams": 2.48 }),
        )
        .await;
    assert_eq!(
        parts(&p),
        [
            (1, 40.61, "logged", None),
            (2, 6.43, "logged", Some(1)),
            (3, 2.48, "logged", Some(2))
        ]
    );
    assert_eq!(s.spool(&s.new).await, (0.0, "empty".into()));
    assert_eq!(s.spool(&third).await.0, 997.52);

    let (status, e) = s.unsplit(&id, 2).await;
    assert_eq!(status, StatusCode::CONFLICT, "the later one first: {e}");
    let p = s.unsplit_ok(&id, 3).await;
    assert_eq!(parts(&p), parts(&first));
    assert_eq!((s.spool(&s.old).await, s.spool(&s.new).await), mid);
    assert_eq!(s.spool(&third).await, (1000.0, "active".into()));
    s.unsplit_ok(&id, 2).await;
    assert_eq!((s.spool(&s.old).await, s.spool(&s.new).await), start);
}

/// Parts sit next to each other, before the print's next filament.
#[tokio::test]
async fn parts_are_listed_together() {
    let s = shop(100.0).await;
    let gcode = orca_gcode(&[(PRESET, "20"), ("Other", "10")]);
    let (_, p) = post_gcode(&s.app, "Two.gcode", &gcode).await;
    let id = p["id"].as_str().unwrap().to_string();
    let p = s.split_ok(&id, 1, s.body(5.0)).await;
    let order: Vec<i64> = parts(&p).iter().map(|x| x.0).collect();
    assert_eq!(order, [1, 3, 2]);
}

/// Undo on one part puts back only that part; Undo split then still puts
/// everything back.
#[tokio::test]
async fn one_part_is_undone() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    s.split_ok(&id, 1, s.body(8.91)).await;
    let undo = |slot: i64| {
        let uri = format!("/prints/{id}/slots/{slot}/undo");
        let app = s.app.clone();
        async move { call(&app, Method::POST, &uri, None).await }
    };
    let (status, p) = undo(2).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(
        parts(&p),
        [(1, 40.61, "logged", None), (2, 8.91, "pending", Some(1))]
    );
    assert_eq!(s.spool(&s.new).await.0, 1000.0);
    // Its grams belong to the split, so it can't be taken off or changed.
    let slot = format!("/prints/{id}/slots/2");
    let (status, e) = call(&s.app, Method::DELETE, &slot, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    let (status, e) = call(&s.app, Method::PUT, &slot, Some(json!({ "grams": 5 }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    // It can be taken from a spool again.
    let (status, p) = call(
        &s.app,
        Method::PUT,
        &slot,
        Some(json!({ "spool_id": s.new })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(s.spool(&s.new).await.0, 991.09);

    let (_, p) = undo(1).await;
    assert_eq!(p["slots"][0]["status"], "pending", "{p}");
    let (_, p) = undo(2).await;
    assert_eq!(p["slots"][1]["status"], "pending", "{p}");
    let (status, e) = call(
        &s.app,
        Method::DELETE,
        &format!("/prints/{id}/slots/1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(parts(&p), [(1, 49.52, "logged", None)]);
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
    assert_eq!(s.spool(&s.new).await, (1000.0, "active".into()));
}

/// The "Ran out" line undone from the spool's history isn't given back a
/// second time with the split.
#[tokio::test]
async fn the_emptying_is_undone_once() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    s.split_ok(&id, 1, s.body(8.91)).await;
    let e = s.events(&s.old).await[0].clone();
    let (status, c) = call(
        &s.app,
        Method::POST,
        &format!("/spools/{}/weight", s.old),
        Some(json!({ "kind": "correction", "delta_g": 59.39, "undoes": e["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    assert_eq!(c["spool"]["remaining_weight_g"], 59.39);
    s.unsplit_ok(&id, 2).await;
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
}

/// Deleting the print puts back everything it changed.
#[tokio::test]
async fn deleting_a_split_print_puts_it_all_back() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    s.split_ok(&id, 1, s.body(8.91)).await;
    let (status, _) = call(&s.app, Method::DELETE, &format!("/prints/{id}"), None).await;
    assert!(status.is_success());
    assert_eq!(s.spool(&s.old).await, (100.0, "active".into()));
    assert_eq!(s.spool(&s.new).await, (1000.0, "active".into()));
    let usage = s.get("/stats/usage").await;
    assert_eq!(usage["totals"]["grams"], 0.0, "{usage}");
    assert_eq!(usage["totals"]["other_grams"], 0.0, "{usage}");
}

/// Of an entry of several spools only the one in use is empty.
#[tokio::test]
async fn an_entry_of_several_loses_only_the_spool_in_use() {
    let s = shop(100.0).await;
    for (left, part) in [(2100.0, 8.91), (2020.0, 8.91)] {
        let mut body = new_spool("Oak", "#aa8866", left);
        body["initial_weight_g"] = json!(3000);
        body["spool_count"] = json!(3);
        body["status"] = json!("active");
        let (status, pack) = call(&s.app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{pack}");
        let pack = pack["id"].as_str().unwrap().to_string();
        let id = s.logged(&format!("Pack{left}.gcode"), "49.52", &pack).await;
        let before = s.spool(&pack).await;
        s.split_ok(
            &id,
            1,
            json!({ "finished_spool_id": s.new, "finished_grams": part }),
        )
        .await;
        assert_eq!(s.spool(&pack).await, (2000.0, "active".into()), "{left}");
        s.unsplit_ok(&id, 2).await;
        assert_eq!(s.spool(&pack).await, before, "{left}");
    }
}

/// Printed again, the parts are one filament, from the spool that finished
/// it; and so they are for a job the printer runs again.
#[tokio::test]
async fn a_reprint_has_one_filament() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    s.split_ok(&id, 1, s.body(8.91)).await;
    let (status, again) = call(&s.app, Method::POST, &format!("/prints/{id}/again"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(parts(&again), [(1, 49.52, "logged", None)]);
    assert_eq!(again["slots"][0]["spool_id"], s.new.as_str());

    let me: uuid::Uuid = s
        .pool
        .scalar(rollcall::db::q("SELECT owner_id FROM prints LIMIT 1"))
        .await
        .unwrap();
    let runs = vec![("job".to_string(), id.parse().unwrap())];
    let reprint = rollcall::repo::prints::reprint_of(&s.pool, me, &runs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reprint.slots.len(), 1);
    assert_eq!(reprint.slots[0].slot, 1);
    assert_eq!(reprint.slots[0].grams.to_string(), "49.52");
}

/// A project counts the print's filament once, and a price changed since
/// changes neither the split print's cost nor the one put back.
#[tokio::test]
async fn a_split_keeps_what_the_print_cost() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let (_, project) = call(
        &s.app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Shelf" })),
    )
    .await;
    call(
        &s.app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": project["id"], "outcome": "success" })),
    )
    .await;
    let totals = || async {
        let all = s.get("/projects").await;
        (all[0]["grams"].clone(), all[0]["costs"].clone())
    };
    let before = totals().await;
    s.pool
        .run(
            rollcall::db::q("UPDATE spools SET purchase_price = 40 WHERE id = $1")
                .bind(s.old.parse::<uuid::Uuid>().unwrap()),
        )
        .await
        .unwrap();
    s.split_ok(&id, 1, s.body(8.91)).await;
    assert_eq!(totals().await, before);
    s.unsplit_ok(&id, 2).await;
    assert_eq!(totals().await, before);
}

/// Every spool it changes must be one you can change.
#[tokio::test]
async fn a_split_needs_edit_on_every_spool() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    // The new spool now belongs to someone else, who doesn't share it.
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let other = rollcall::repo::accounts::create_user(&s.pool, "other", &hash, true)
        .await
        .unwrap();
    let give = |spool: String, to: uuid::Uuid| {
        let pool = s.pool.clone();
        async move {
            pool.run(
                rollcall::db::q("UPDATE spools SET owner_id = $2 WHERE id = $1")
                    .bind(spool.parse::<uuid::Uuid>().unwrap())
                    .bind(to),
            )
            .await
            .unwrap();
        }
    };
    let me: uuid::Uuid = s
        .pool
        .scalar(rollcall::db::q("SELECT owner_id FROM prints LIMIT 1"))
        .await
        .unwrap();
    for spool in [&s.new, &s.old] {
        give(spool.clone(), other.id).await;
        let (status, _) = s.split(&id, 1, s.body(8.91)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        give(spool.clone(), me).await;
    }
    s.split_ok(&id, 1, s.body(8.91)).await;
    for spool in [&s.new, &s.old] {
        give(spool.clone(), other.id).await;
        let (status, _) = s.unsplit(&id, 2).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        give(spool.clone(), me).await;
    }
    assert_eq!(s.spool(&s.old).await.0, 0.0);
    assert_eq!(s.spool(&s.new).await.0, 991.09);
    s.unsplit_ok(&id, 2).await;
}

/// A split comes back from a backup, and can still be undone; a backup from
/// before splits has its prints whole.
#[tokio::test]
async fn a_split_is_backed_up_and_older_backups_have_none() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    st.uploads = Arc::new(test_upload_dir());
    let app = signed_in(st).await;
    let old = add(&app, 100.0, "active").await;
    let new = add(&app, 1000.0, "sealed").await;
    let s = Shop {
        app,
        pool,
        old,
        new,
    };
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let split = s.split_ok(&id, 1, s.body(8.91)).await;
    let zip = crate::backups::backup_zip(&s.app, &backups).await;
    s.unsplit_ok(&id, 2).await;

    let restore = |files: Vec<(String, Vec<u8>)>| {
        let app = s.app.clone();
        async move {
            let (status, body) = crate::backups::restore_upload(&app, &files).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    restore(crate::backups::unzip(&zip)).await;
    assert_eq!(s.print(&id).await, split);
    s.unsplit_ok(&id, 2).await;
    assert_eq!(s.spool(&s.old).await, (50.48, "active".into()));
    assert_eq!(s.spool(&s.new).await, (1000.0, "sealed".into()));

    // As an older version wrote it: without the columns.
    let zip = crate::backups::backup_zip(&s.app, &backups).await;
    let older = crate::backups::edit_data(&zip, |text| {
        let mut data: Value = serde_json::from_str(&text).unwrap();
        for row in data["tables"]["print_slots"].as_array_mut().unwrap() {
            for column in [
                "split_from",
                "emptied_event_id",
                "split_spool_id",
                "ran_out_was_sealed",
                "finished_was_sealed",
            ] {
                assert!(row.as_object_mut().unwrap().remove(column).is_some());
            }
        }
        data.to_string()
    });
    restore(older).await;
    assert_eq!(parts(&s.print(&id).await), [(1, 49.52, "logged", None)]);
    s.split_ok(&id, 1, s.body(8.91)).await;
    std::fs::remove_dir_all(backups).ok();
}

/// A part put back and taken from another spool since: undoing the split
/// gives that spool its part back and leaves it open.
#[tokio::test]
async fn a_part_taken_from_another_spool_since() {
    let s = shop(100.0).await;
    let sealed = add(&s.app, 1000.0, "sealed").await;
    let third = add(&s.app, 700.0, "active").await;
    let id = s.waiting("Caddy.gcode", "49.52").await;
    let body = json!({ "ran_out_spool_id": sealed, "finished_spool_id": s.new,
                       "finished_grams": 8.91 });
    s.split_ok(&id, 1, body).await;
    call(
        &s.app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    let (status, p) = call(
        &s.app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "spool_id": third })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    s.unsplit_ok(&id, 2).await;
    assert_eq!(s.spool(&third).await, (700.0, "active".into()));
    assert_eq!(s.spool(&sealed).await, (1000.0, "active".into()));
}

/// Merging a spool into another entry drops its history, so a split it was
/// part of stays: undoing it would take the filament a second time.
#[tokio::test]
async fn a_split_stays_after_its_spools_were_merged() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let split = s.split_ok(&id, 1, s.body(8.91)).await;
    let (status, m) = call(
        &s.app,
        Method::POST,
        &format!("/spools/{}/merge", s.new),
        Some(json!({ "spool_ids": [s.old] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    let (status, e) = s.unsplit(&id, 2).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(parts(&s.print(&id).await), parts(&split));
    assert_eq!(s.spool(&s.new).await.0, 991.09);
}

/// A spool deleted since gets nothing back; the other one does.
#[tokio::test]
async fn a_split_undone_after_a_spool_was_deleted() {
    let s = shop(100.0).await;
    // Logged on the one that's gone: it waits for a spool.
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    s.split_ok(&id, 1, s.body(8.91)).await;
    let (status, _) = call(&s.app, Method::DELETE, &format!("/spools/{}", s.old), None).await;
    assert!(status.is_success());
    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(parts(&p), [(1, 49.52, "pending", None)]);
    assert_eq!(s.spool(&s.new).await.0, 1000.0);
    // Logged on the one that's still there: it goes back to that one.
    let old = add(&s.app, 100.0, "active").await;
    let id = s.logged("Hook.gcode", "49.52", &s.new).await;
    let body = json!({ "ran_out_spool_id": old, "finished_spool_id": s.new, "finished_grams": 9 });
    s.split_ok(&id, 1, body).await;
    call(&s.app, Method::DELETE, &format!("/spools/{old}"), None).await;
    let p = s.unsplit_ok(&id, 2).await;
    assert_eq!(parts(&p), [(1, 49.52, "logged", None)]);
    assert_eq!(s.spool(&s.new).await.0, 950.48);
}

/// An order counts what its print used and cost once.
#[tokio::test]
async fn an_order_counts_a_split_print_once() {
    let s = shop(100.0).await;
    let id = s.logged("Caddy.gcode", "49.52", &s.old).await;
    let (status, o) = call(
        &s.app,
        Method::POST,
        "/orders",
        Some(json!({ "items": [{ "description": "Caddy" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{o}");
    let (order, item) = (
        o["id"].as_str().unwrap(),
        o["items"][0]["id"].as_str().unwrap(),
    );
    let (status, before) = call(
        &s.app,
        Method::POST,
        &format!("/orders/{order}/items/{item}/prints"),
        Some(json!({ "print_id": id, "pieces": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{before}");
    // Orders show whole tenths.
    assert_eq!(before["grams"], 49.5);
    s.split_ok(&id, 1, s.body(8.91)).await;
    let after = s.get(&format!("/orders/{order}")).await;
    for k in ["grams", "cost", "printed"] {
        assert_eq!(after[k], before[k], "{k}");
    }
}
