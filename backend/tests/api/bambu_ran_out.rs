//! A Bambu Lab printer whose spool ran out partway: what its reports show is
//! offered as a split on the Prints page, and nothing is taken until it's
//! confirmed.

use super::*;
use rollcall::models::Live;
use std::collections::HashMap;
use tokio::{sync::RwLock, task::JoinHandle};

/// The print error `0700_8011`: the filament in the AMS ran out.
const RUNOUT: i64 = 0x0700_8011;
/// An error that isn't about the filament running out.
const OTHER: i64 = 0x0300_8003;

/// A printer that shares a print of one filament (Caddy, 49.52 g) and one of
/// two (Duo), with an old spool in its slot 0 and a new one on the shelf.
struct Shop {
    pool: rollcall::db::Db,
    app: Router,
    owner: uuid::Uuid,
    printer: String,
    old: String,
    new: String,
    sim: sim_bambu::Printer,
    live: Arc<RwLock<Live>>,
    task: JoinHandle<()>,
    marks: std::cell::Cell<i32>,
}

impl Drop for Shop {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn spool(app: &Router, grams: f64) -> String {
    let mut body = new_spool("Oak", "#FF0000", grams);
    body["status"] = json!("active");
    let (status, s) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

async fn shop() -> Shop {
    shop_with(HashMap::from([
        (
            "/cache/Caddy.gcode.3mf".to_string(),
            sim_bambu::three_mf("PETG", "#FF0000", "Oak PETG", "49.52"),
        ),
        (
            "/cache/Duo.gcode.3mf".to_string(),
            sim_bambu::three_mf(
                "PETG;PLA",
                "#FF0000;#FFFFFF",
                "Oak PETG\";\"White PLA",
                "40,10",
            ),
        ),
    ]))
    .await
}

async fn shop_with(files: HashMap<String, Vec<u8>>) -> Shop {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let old = spool(&app, 60.0).await;
    let new = spool(&app, 1000.0).await;
    let (_, p) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer = p["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01S00A",
                   "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sim = sim_bambu::start("01S00A", "12345678", files).await;
    let live = Arc::new(RwLock::new(Live::default()));
    let task = follow(&pool, &printer, owner, &sim, &live);
    let shop = Shop {
        pool,
        app,
        owner,
        printer,
        old,
        new,
        sim,
        live,
        task,
        marks: 0.into(),
    };
    shop.put(0, &shop.old).await;
    shop
}

fn follow(
    pool: &rollcall::db::Db,
    printer: &str,
    owner: uuid::Uuid,
    sim: &sim_bambu::Printer,
    live: &Arc<RwLock<Live>>,
) -> JoinHandle<()> {
    tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01S00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live.clone(),
    ))
}

impl Shop {
    /// Sends a report and waits until Rollcall is done with it: the
    /// temperature in the next one shows only then.
    async fn report(&self, print: Value) {
        let mark = self.marks.get() + 1;
        self.marks.set(mark);
        self.sim.reports.send(json!({ "print": print })).unwrap();
        self.sim
            .reports
            .send(json!({"print": {"chamber_temper": mark}}))
            .unwrap();
        until("the report was read", || async {
            let live = self.live.read().await;
            live.telemetry
                .chamber
                .as_ref()
                .is_some_and(|c| c.current_c == mark.into())
        })
        .await;
    }

    /// Starts a job and prints from `tray` at 40%.
    async fn start(&self, name: &str, at: &str, tray: i16) {
        self.report(
            json!({"gcode_state": "PREPARE", "subtask_name": name, "task_id": "0", "print_error": 0,
                   "mc_percent": 0, "gcode_file": "/data/Metadata/plate_1.gcode",
                   "gcode_start_time": at}),
        )
        .await;
        self.run(40, tray).await;
    }

    async fn run(&self, percent: i32, tray: i16) {
        self.report(
            json!({"gcode_state": "RUNNING", "mc_percent": percent, "print_error": 0,
                   "ams": {"tray_now": tray.to_string()}}),
        )
        .await;
    }

    async fn pause(&self, percent: i32, error: i64) {
        self.report(
            json!({"gcode_state": "PAUSE", "mc_percent": percent, "print_error": error,
                   "ams": {"tray_now": "255"}}),
        )
        .await;
    }

    async fn end(&self, state: &str) {
        self.report(json!({"gcode_state": state, "mc_percent": 100}))
            .await;
    }

    /// Stops following, as when Rollcall is turned off.
    async fn off(&mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
        // The simulated printer notices its connection is gone.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    fn on(&mut self) {
        self.live = Default::default();
        self.task = follow(&self.pool, &self.printer, self.owner, &self.sim, &self.live);
    }

    async fn put(&self, slot: i64, spool: &str) {
        let got = put_in_printer(&self.app, &self.printer, slot, spool).await;
        assert_eq!(got, spool);
    }

    async fn holds(&self, id: &str) -> f64 {
        let (_, s) = call(&self.app, Method::GET, &format!("/spools/{id}"), None).await;
        s["remaining_weight_g"].as_f64().unwrap()
    }

    async fn untouched(&self) {
        assert_eq!(self.holds(&self.old).await, 60.0);
        assert_eq!(self.holds(&self.new).await, 1000.0);
    }

    /// The prints, newest first, which must be `n`.
    async fn prints(&self, n: usize) -> Vec<Value> {
        let (_, list) = call(&self.app, Method::GET, "/prints", None).await;
        let list = list.as_array().unwrap().clone();
        assert_eq!(list.len(), n, "{list:?}");
        list
    }

    async fn ask(&self, method: Method, print: &Value, path: &str, body: Option<Value>) -> Value {
        let uri = format!("/prints/{}/slots/{path}", print["id"].as_str().unwrap());
        let (status, v) = call(&self.app, method, &uri, body).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {v}");
        v
    }
}

/// That a slot waits with a spool offered as having run out.
fn offered(slot: &Value, percent: i64, old: Option<&str>, new: Option<&str>) {
    assert_eq!(slot["status"], "pending", "{slot}");
    assert_eq!(slot["ran_out_at"], percent, "{slot}");
    assert_eq!(slot["ran_out_spool_id"], json!(old), "{slot}");
    assert_eq!(slot["spool_id"], json!(new), "{slot}");
}

/// That a slot was logged as ever, with nothing offered.
fn logged(slot: &Value, spool: &str) {
    assert_eq!(slot["status"], "logged", "{slot}");
    assert_eq!(slot["spool_id"], spool, "{slot}");
    assert_eq!(slot["ran_out_at"], Value::Null, "{slot}");
}

#[tokio::test]
async fn a_spool_that_ran_out_is_offered_and_taken_once_confirmed() {
    let s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(82, RUNOUT).await;
    s.put(0, &s.new).await;
    s.run(83, 0).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 82, Some(&s.old), Some(&s.new));
    assert_eq!(p["slots"][0]["grams"], 49.52);
    assert_eq!(p["slots"][0]["ran_out_again_at"], Value::Null);
    s.untouched().await;
    // It's one of the prints that wait for you.
    let (_, waiting) = call(&s.app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(waiting.as_array().unwrap().len(), 1);

    // The same end reported again changes nothing.
    s.end("FINISH").await;
    s.prints(1).await;
    s.untouched().await;

    let p = s
        .ask(
            Method::POST,
            &p,
            "1/split",
            Some(
                json!({"ran_out_spool_id": s.old, "finished_spool_id": s.new,
                        "finished_grams": 8.91}),
            ),
        )
        .await;
    logged(&p["slots"][0], &s.old);
    logged(&p["slots"][1], &s.new);
    assert_eq!(p["slots"][0]["grams"], 40.61);
    assert_eq!(s.holds(&s.old).await, 0.0, "what was left on it went too");
    assert_eq!(s.holds(&s.new).await, 991.09);

    // Undone, it waits again with the same offer.
    let p = s.ask(Method::DELETE, &p, "2/split", None).await;
    assert_eq!(p["slots"].as_array().unwrap().len(), 1, "{p}");
    offered(&p["slots"][0], 82, Some(&s.old), Some(&s.new));
    s.untouched().await;
}

#[tokio::test]
async fn a_spool_that_did_not_run_out_is_logged_as_ever() {
    let s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(60, OTHER).await;
    s.run(61, 0).await;
    // Said after the pause.
    s.put(0, &s.new).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 60, Some(&s.old), Some(&s.new));
    s.untouched().await;

    // Logging it once more takes nothing by itself either.
    let id = p["id"].as_str().unwrap();
    let (status, again) = call(&s.app, Method::POST, &format!("/prints/{id}/again"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again["slots"][0]["status"], "pending", "{again}");
    assert_eq!(again["slots"][0]["ran_out_at"], Value::Null, "{again}");
    s.untouched().await;

    // Another account has no say in it.
    let (other, _) = as_user(&s.pool, "other").await;
    let uri = format!("/prints/{id}/slots/1/ran-out");
    let (status, _) = call(&other, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let p = s.ask(Method::DELETE, &p, "1/ran-out", None).await;
    let slot = &p["slots"][0];
    assert_eq!(slot["status"], "pending", "{slot}");
    assert_eq!(slot["ran_out_at"], Value::Null, "{slot}");
    assert_eq!(slot["ran_out_spool_id"], Value::Null, "{slot}");
    assert_eq!(slot["spool_id"], s.new.as_str(), "{slot}");
    s.untouched().await;
    let p = s
        .ask(Method::PUT, &p, "1", Some(json!({"spool_id": s.new})))
        .await;
    logged(&p["slots"][0], &s.new);
    assert_eq!(s.holds(&s.new).await, 950.48);
    assert_eq!(s.holds(&s.old).await, 60.0);
}

/// Taken from one spool without answering the offer: that answers it.
#[tokio::test]
async fn taking_it_from_one_spool_settles_the_offer() {
    let s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(82, RUNOUT).await;
    s.run(83, 0).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    // Nobody said which spool went in, so it isn't guessed.
    offered(&p["slots"][0], 82, Some(&s.old), None);
    let p = s
        .ask(Method::PUT, &p, "1", Some(json!({"spool_id": s.new})))
        .await;
    logged(&p["slots"][0], &s.new);
    let p = s.ask(Method::POST, &p, "1/undo", None).await;
    assert_eq!(p["slots"][0]["status"], "pending");
    assert_eq!(p["slots"][0]["ran_out_at"], Value::Null, "{p}");
}

#[tokio::test]
async fn pauses_that_say_nothing_log_the_print_as_ever() {
    let s = shop().await;
    // Paused, and on with the same spool.
    s.start("Caddy", "1764500000", 0).await;
    s.pause(30, 0).await;
    s.run(41, 0).await;
    s.pause(50, OTHER).await;
    s.run(51, 0).await;
    s.end("FINISH").await;
    logged(&s.prints(1).await[0]["slots"][0], &s.old);
    assert_eq!(s.holds(&s.old).await, 10.48);

    // The wrong spool put right without a pause.
    s.start("Caddy", "1764503600", 0).await;
    s.put(0, &s.new).await;
    s.run(60, 0).await;
    s.end("FINISH").await;
    logged(&s.prints(2).await[0]["slots"][0], &s.new);
    assert_eq!(s.holds(&s.new).await, 950.48);

    // A percent that says nothing.
    for (i, percent) in [0, 100].into_iter().enumerate() {
        s.report(
            json!({"gcode_state": "PREPARE", "subtask_name": "Caddy", "task_id": "0",
                   "gcode_start_time": format!("176460000{i}"), "mc_percent": 0}),
        )
        .await;
        s.run(percent, 0).await;
        s.pause(percent, RUNOUT).await;
        s.run(percent, 0).await;
        s.end("FINISH").await;
        logged(&s.prints(3 + i).await[0]["slots"][0], &s.new);
    }
}

/// A print that failed or was cancelled takes its share as ever, and the
/// next one, the same job again or another, starts without its notes.
#[tokio::test]
async fn notes_of_a_stopped_print_are_not_the_next_ones() {
    let s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(50, RUNOUT).await;
    s.put(0, &s.new).await;
    s.run(75, 0).await;
    s.report(json!({"gcode_state": "FAILED", "mc_percent": 0}))
        .await;
    let p = s.prints(1).await.remove(0);
    logged(&p["slots"][0], &s.new);
    assert_eq!(p["slots"][0]["grams"], 37.14);
    assert_eq!(p["outcome"], "failed");

    // The same start time: to Rollcall the same job.
    for (i, at) in ["1764500000", "1764503600"].into_iter().enumerate() {
        s.start("Caddy", at, 0).await;
        s.end("FINISH").await;
        logged(&s.prints(2 + i).await[0]["slots"][0], &s.new);
    }
}

/// The last print was never seen to end, and the next has the same key.
#[tokio::test]
async fn notes_of_a_print_not_seen_to_end_are_not_the_next_ones() {
    let mut s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(82, RUNOUT).await;
    s.off().await;
    s.put(0, &s.new).await;
    s.on();
    s.start("Caddy", "1764500000", 0).await;
    s.off().await;
    // By now it's past the percent noted for the last one.
    s.on();
    s.report(
        json!({"gcode_state": "RUNNING", "subtask_name": "Caddy", "task_id": "0",
               "gcode_start_time": "1764500000", "mc_percent": 90, "ams": {"tray_now": "0"}}),
    )
    .await;
    s.end("FINISH").await;
    logged(&s.prints(1).await[0]["slots"][0], &s.new);
}

#[tokio::test]
async fn notes_outlast_a_restart() {
    for ends_while_away in [false, true] {
        let mut s = shop().await;
        s.start("Caddy", "1764500000", 0).await;
        s.pause(82, RUNOUT).await;
        s.off().await;
        // Changed by hand while the printer isn't followed.
        s.put(0, &s.new).await;
        s.on();
        let job = |state: &str, percent: i32| {
            json!({"gcode_state": state, "subtask_name": "Caddy", "task_id": "0",
                   "gcode_file": "/data/Metadata/plate_1.gcode",
                   "gcode_start_time": "1764500000", "mc_percent": percent,
                   "print_error": if state == "PAUSE" { RUNOUT } else { 0 },
                   "ams": {"tray_now": "0"}})
        };
        if !ends_while_away {
            s.report(job("PAUSE", 82)).await;
            s.run(83, 0).await;
        }
        s.report(job("FINISH", 100)).await;
        let p = s.prints(1).await.remove(0);
        offered(&p["slots"][0], 82, Some(&s.old), Some(&s.new));
        s.untouched().await;

        // Back once more after it ended: it's the same print.
        s.off().await;
        s.on();
        s.report(job("FINISH", 100)).await;
        s.prints(1).await;
        s.untouched().await;
    }
}

#[tokio::test]
async fn a_spool_changed_by_its_tag_counts_too() {
    let s = shop().await;
    let tray = |uuid: &str| {
        json!({"tray_now": "255", "ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PETG", "tray_color": "FF0000FF", "tray_uuid": uuid}]}]})
    };
    let (a, b) = ("A".repeat(32), "B".repeat(32));
    // Both tags are known: each was in the slot with its spool picked.
    s.put(0, &s.new).await;
    s.report(json!({"gcode_state": "IDLE", "ams": tray(&b)}))
        .await;
    s.report(json!({"ams": {"tray_now": "255", "ams": [{"id": "0", "tray": [{"id": "0"}]}]}}))
        .await;
    s.put(0, &s.old).await;
    s.report(json!({"ams": tray(&a)})).await;

    s.start("Caddy", "1764500000", 0).await;
    // The new spool's tag comes in the report that says it paused.
    s.report(json!({"gcode_state": "PAUSE", "mc_percent": 82, "ams": tray(&b)}))
        .await;
    s.run(83, 0).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 82, Some(&s.old), Some(&s.new));
    s.untouched().await;
}

#[tokio::test]
async fn the_ams_moving_on_to_another_slot_is_offered_for_one_filament() {
    let s = shop().await;
    s.put(1, &s.new).await;
    s.start("Caddy", "1764500000", 0).await;
    s.run(55, 1).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 55, Some(&s.old), Some(&s.new));
    s.untouched().await;

    // Two filaments: that, and a pause between them, is a change of color.
    s.report(json!({"mapping": [0, 1]})).await;
    s.start("Duo", "1764503600", 0).await;
    s.run(50, 1).await;
    s.pause(60, 0).await;
    s.run(60, 0).await;
    s.end("FINISH").await;
    let p = s.prints(2).await.remove(0);
    logged(&p["slots"][0], &s.old);
    logged(&p["slots"][1], &s.new);
    assert_eq!(s.holds(&s.old).await, 20.0);
    assert_eq!(s.holds(&s.new).await, 990.0);
}

#[tokio::test]
async fn of_two_filaments_only_the_one_that_ran_out_waits() {
    let s = shop().await;
    let white = spool(&s.app, 500.0).await;
    s.put(1, &white).await;
    s.report(json!({"mapping": [0, 1]})).await;
    s.start("Duo", "1764500000", 1).await;
    s.run(50, 0).await;
    s.pause(70, RUNOUT).await;
    s.put(0, &s.new).await;
    s.run(71, 0).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 70, Some(&s.old), Some(&s.new));
    logged(&p["slots"][1], &white);
    s.untouched().await;

    // Two filaments from one tray, changed by hand at a color change.
    s.report(json!({"mapping": [254, 254]})).await;
    s.put(254, &s.old).await;
    s.start("Duo", "1764503600", 254).await;
    s.pause(60, 0).await;
    s.put(254, &white).await;
    s.run(61, 254).await;
    s.end("FINISH").await;
    for slot in s.prints(2).await[0]["slots"].as_array().unwrap() {
        logged(slot, &white);
    }
}

/// A spool put in partway that ran out too: the first is offered, and the
/// second part says where to split it.
#[tokio::test]
async fn a_second_spool_that_ran_out_is_said_on_its_part() {
    let s = shop().await;
    s.start("Caddy", "1764500000", 0).await;
    s.pause(50, RUNOUT).await;
    s.put(0, &s.new).await;
    s.run(51, 0).await;
    s.pause(75, RUNOUT).await;
    let third = spool(&s.app, 1000.0).await;
    s.put(0, &third).await;
    s.run(76, 0).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 50, Some(&s.old), Some(&s.new));
    assert_eq!(p["slots"][0]["ran_out_again_at"], 75, "{p}");

    let split = |old: &str, new: &str, grams: f64| {
        Some(json!({"ran_out_spool_id": old, "finished_spool_id": new, "finished_grams": grams}))
    };
    let p = s
        .ask(Method::POST, &p, "1/split", split(&s.old, &s.new, 24.76))
        .await;
    assert_eq!(p["slots"][0]["ran_out_again_at"], Value::Null, "{p}");
    assert_eq!(p["slots"][1]["ran_out_again_at"], 75, "{p}");
    let p = s
        .ask(Method::POST, &p, "2/split", split(&s.new, &third, 12.38))
        .await;
    assert_eq!(p["slots"].as_array().unwrap().len(), 3);
    for slot in p["slots"].as_array().unwrap() {
        assert_eq!(slot["ran_out_again_at"], Value::Null, "{p}");
    }
    assert_eq!(s.holds(&third).await, 987.62);
    // Undoing the second split says it again, and it can be turned down.
    let p = s.ask(Method::DELETE, &p, "3/split", None).await;
    assert_eq!(p["slots"][1]["ran_out_again_at"], 75, "{p}");
    let p = s.ask(Method::DELETE, &p, "2/ran-out", None).await;
    logged(&p["slots"][1], &s.new);
    assert_eq!(p["slots"][1]["ran_out_again_at"], Value::Null, "{p}");
}

/// A printer that doesn't share its files: the print waits for its grams,
/// and a slice that waits for it has them.
#[tokio::test]
async fn a_print_without_its_file_is_offered_too() {
    let s = shop_with(HashMap::new()).await;
    let ams = |remain: i32| {
        json!({"tray_now": "0", "ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PETG", "tray_color": "FF0000FF", "remain": remain,
             "tray_weight": "1000"}]}]})
    };
    s.report(json!({"gcode_state": "IDLE", "ams": ams(50)}))
        .await;
    s.start("Lid", "1764500000", 0).await;
    s.pause(82, RUNOUT).await;
    s.put(0, &s.new).await;
    s.run(83, 0).await;
    s.report(json!({"ams": ams(10)})).await;
    s.end("FINISH").await;
    let p = s.prints(1).await.remove(0);
    offered(&p["slots"][0], 82, Some(&s.old), Some(&s.new));
    assert_eq!(p["slots"][0]["grams"], Value::Null);
    // The count compares one spool with another, also once it settles.
    assert_eq!(p["slots"][0]["estimated_grams"], Value::Null, "{p}");
    s.report(json!({"ams": ams(9)})).await;
    let p = s.prints(1).await.remove(0);
    assert_eq!(p["slots"][0]["estimated_grams"], Value::Null, "{p}");
    let p = s
        .ask(
            Method::POST,
            &p,
            "1/split",
            Some(
                json!({"ran_out_spool_id": s.old, "finished_spool_id": s.new,
                        "grams": 20, "finished_grams": 3.6}),
            ),
        )
        .await;
    logged(&p["slots"][0], &s.old);

    // A slice from the slicer waits for the next print. Its preset was just
    // remembered as the filament in the slot, which alone would log it.
    let (_, slice) = post_slice(&s.app, "Box", &orca_gcode(&[("Oak PETG", "30")])).await;
    assert_eq!(slice["awaiting_print"], true, "{slice}");
    s.start("Box_plate_1", "1764503600", 0).await;
    s.pause(40, RUNOUT).await;
    s.run(41, 0).await;
    let before = s.holds(&s.new).await;
    s.end("FINISH").await;
    let p = s.prints(2).await.remove(0);
    assert_eq!(p["id"], slice["id"]);
    offered(&p["slots"][0], 40, Some(&s.new), None);
    assert_eq!(s.holds(&s.new).await, before);
}

/// Picking the spool while the printer's reports are being written down, as
/// happens during a pause: SQLite must wait for that, not refuse.
#[tokio::test]
async fn a_spool_can_be_picked_while_the_printer_reports() {
    let s = shop().await;
    let (pool, printer) = (s.pool.clone(), s.printer.parse().unwrap());
    let writes = tokio::spawn(async move {
        loop {
            rollcall::repo::connections::set_job(&pool, printer, "job", false)
                .await
                .unwrap();
        }
    });
    for _ in 0..60 {
        s.put(0, &s.new).await;
        s.put(0, &s.old).await;
    }
    writes.abort();
}
