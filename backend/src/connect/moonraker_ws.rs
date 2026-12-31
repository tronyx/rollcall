//! Moonraker's WebSocket (`/websocket`, JSON-RPC 2.0): Rollcall subscribes
//! to the print's state and hears when the history changes, so it doesn't
//! have to ask every few seconds. It names itself to Moonraker, as an agent
//! where it can, which lets a Klipper macro tell it which spool is on a tool
//! (see [`SET_SPOOL`]).

use super::{
    dial::Dial,
    moonraker::Klipper,
    ws::{Incoming, OpenError, Socket},
};
use crate::logging::mask;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Duration};

/// The method Rollcall registers with Moonraker as an agent. A Klipper
/// macro calls it with
/// `{action_call_remote_method("rollcall_set_spool", tool=0, spool="A-12")}`:
/// the spool with that label code (or id) goes in that tool's slot, and an
/// empty `spool` empties it.
pub const SET_SPOOL: &str = "rollcall_set_spool";

/// How long an answer to a request is waited for.
const ANSWER_WAIT: Duration = Duration::from_secs(15);
/// The most messages kept while waiting for an answer.
const MAX_QUEUED: usize = 256;

/// What Moonraker told Rollcall without being asked.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// Part of the printer's state changed: the `status` object's changes.
    Status(Value),
    /// A job was added to the print history, or one in it ended.
    History,
    /// Klipper is up (again): what was subscribed to has to be asked again.
    KlippyReady,
    /// Klipper stopped: `shutdown` or `disconnected`.
    KlippyDown(&'static str),
    /// A Klipper macro called [`SET_SPOOL`].
    SetSpool(Value),
    /// The socket is alive, with nothing Rollcall acts on.
    Nothing,
}

/// A message that isn't the answer to a request.
fn notice(v: &Value) -> Notice {
    let params = v.get("params").cloned().unwrap_or(Value::Null);
    match v.get("method").and_then(Value::as_str) {
        Some("notify_status_update") => match params.get(0) {
            Some(status) => Notice::Status(status.clone()),
            None => Notice::Nothing,
        },
        Some("notify_history_changed") => Notice::History,
        Some("notify_klippy_ready") => Notice::KlippyReady,
        Some("notify_klippy_shutdown") => Notice::KlippyDown("shutdown"),
        Some("notify_klippy_disconnected") => Notice::KlippyDown("disconnected"),
        Some(m) if m == SET_SPOOL => Notice::SetSpool(params),
        _ => Notice::Nothing,
    }
}

/// What to ask for: the print's state as it changes, with the objects in its
/// file and those excluded, the heaters and the speed the printer has, and
/// on a Snapmaker U1 its toolheads' filament too.
fn subscription(klipper: &Klipper) -> Value {
    let mut objects = json!({ "objects": {
        "print_stats": null,
        "virtual_sdcard": null,
        "exclude_object": ["objects", "excluded_objects"],
    } });
    for (name, fields) in klipper.telemetry_objects() {
        objects["objects"][name] = json!(fields);
    }
    if klipper.snapmaker {
        objects["objects"]["print_task_config"] = json!([
            "filament_type",
            "filament_vendor",
            "filament_sub_type",
            "filament_color_rgba",
            "filament_exist"
        ]);
        objects["objects"]["filament_detect"] = json!(["info"]);
    }
    objects
}

/// An open socket to one Moonraker.
pub struct Feed {
    socket: Socket,
    next_id: u64,
    /// What arrived while an answer was waited for.
    queued: VecDeque<Notice>,
    /// Whether Moonraker took Rollcall as an agent.
    pub agent: bool,
}

impl Feed {
    /// Opens the socket of the Moonraker at `base` (`http://host:port`),
    /// with a oneshot token when it wants a key, and says who's calling.
    pub async fn open(dial: &Dial, base: &str, token: Option<&str>) -> Result<Self, String> {
        let url = url::Url::parse(base).map_err(|e| e.to_string())?;
        let host = url.host_str().ok_or("no host in the address")?;
        let port = url.port_or_known_default().unwrap_or(80);
        let path = match token {
            Some(t) => format!(
                "/websocket?token={}",
                url::form_urlencoded::byte_serialize(t.as_bytes()).collect::<String>()
            ),
            None => "/websocket".to_string(),
        };
        let socket = Socket::open(dial, host, port, &path)
            .await
            .map_err(|e| match e {
                OpenError::Refused(status) => {
                    format!("the address answered {status} instead of opening a WebSocket")
                }
                OpenError::Io(e) => e.to_string(),
            })?;
        let mut feed = Self {
            socket,
            next_id: 1,
            queued: VecDeque::new(),
            agent: false,
        };
        feed.identify().await?;
        Ok(feed)
    }

    /// Tells Moonraker who this is. As an agent Rollcall can be called from
    /// Klipper macros; Moonraker takes one agent of a name, so a second
    /// Rollcall on the same printer is a plain client.
    async fn identify(&mut self) -> Result<(), String> {
        let who = |kind: &str| {
            json!({
                "client_name": "Rollcall",
                "version": env!("CARGO_PKG_VERSION"),
                "type": kind,
                "url": "https://github.com/tronyx/rollcall",
            })
        };
        match self
            .call("server.connection.identify", who("agent"))
            .await?
        {
            Ok(_) => {
                let registered = self
                    .call(
                        "connection.register_remote_method",
                        json!({ "method_name": SET_SPOOL }),
                    )
                    .await?;
                self.agent = registered.is_ok();
            }
            // Not fatal either way: a client that doesn't say who it is
            // still gets its subscriptions.
            Err(_) => {
                let _ = self
                    .call("server.connection.identify", who("other"))
                    .await?;
            }
        }
        Ok(())
    }

    /// Sends a request and waits for its answer. The outer error is the
    /// socket's; the inner one is Moonraker saying no.
    pub async fn call(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, String>, String> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "jsonrpc": "2.0", "method": method, "params": params, "id": id });
        self.socket
            .send_text(&request.to_string())
            .await
            .map_err(|e| e.to_string())?;
        let answer = async {
            loop {
                let Incoming::Text(text) = self.socket.next().await.map_err(|e| e.to_string())?
                else {
                    continue;
                };
                tracing::trace!("Moonraker sent {}", mask::bytes(text.as_bytes()));
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if v.get("id").and_then(Value::as_u64) == Some(id) {
                    return Ok(match v.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("refused").to_string()),
                        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
                let n = notice(&v);
                if n != Notice::Nothing && self.queued.len() < MAX_QUEUED {
                    self.queued.push_back(n);
                }
            }
        };
        tokio::time::timeout(ANSWER_WAIT, answer)
            .await
            .map_err(|_| format!("Moonraker didn't answer {method}"))?
    }

    /// Asks to be told when the print's state changes, and returns the
    /// state as it is now. Klipper forgets this when it restarts.
    pub async fn subscribe(&mut self, klipper: &Klipper) -> Result<Value, String> {
        let result = self
            .call("printer.objects.subscribe", subscription(klipper))
            .await??;
        Ok(result.get("status").cloned().unwrap_or(Value::Null))
    }

    pub async fn ping(&mut self) -> Result<(), String> {
        self.socket.ping().await.map_err(|e| e.to_string())
    }

    /// The next thing Moonraker says. Safe to give up waiting on.
    pub async fn next(&mut self) -> Result<Notice, String> {
        if let Some(n) = self.queued.pop_front() {
            return Ok(n);
        }
        match self.socket.next().await.map_err(|e| e.to_string())? {
            Incoming::Text(text) => {
                tracing::trace!("Moonraker sent {}", mask::bytes(text.as_bytes()));
                Ok(serde_json::from_str::<Value>(&text)
                    .map(|v| notice(&v))
                    .unwrap_or(Notice::Nothing))
            }
            Incoming::Pong => Ok(Notice::Nothing),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscribe_asks_for_heaters() {
        let klipper = Klipper {
            tools: 2,
            extruders: 0b11,
            bed: true,
            toolhead: true,
            gcode_move: true,
            chamber: Some("heater_generic chamber"),
            ..Default::default()
        };
        let o = &subscription(&klipper)["objects"];
        for name in [
            "extruder",
            "extruder1",
            "heater_bed",
            "heater_generic chamber",
        ] {
            assert_eq!(o[name], json!(["temperature", "target"]), "{name}");
        }
        assert_eq!(o["toolhead"], json!(["extruder"]));
        assert_eq!(o["gcode_move"], json!(["speed_factor"]));
        assert!(o["print_stats"].is_null() && o.get("print_stats").is_some());
        // Only what Klipper lists.
        let o = &subscription(&Klipper::default())["objects"];
        assert!(o.get("extruder").is_none() && o.get("heater_bed").is_none());
        assert!(o.get("print_task_config").is_none());
    }

    #[test]
    fn notices_are_told_apart() {
        // As in Moonraker's documentation.
        let update = json!({"jsonrpc": "2.0", "method": "notify_status_update", "params": [
            {"print_stats": {"state": "printing"}, "virtual_sdcard": {"progress": 0.25}},
            578243.57824499
        ]});
        assert_eq!(
            notice(&update),
            Notice::Status(json!({"print_stats": {"state": "printing"},
                                  "virtual_sdcard": {"progress": 0.25}}))
        );
        let history = json!({"jsonrpc": "2.0", "method": "notify_history_changed",
            "params": [{"action": "finished", "job": {"job_id": "000001"}}]});
        assert_eq!(notice(&history), Notice::History);
        assert_eq!(
            notice(&json!({"jsonrpc": "2.0", "method": "notify_klippy_shutdown"})),
            Notice::KlippyDown("shutdown")
        );
        assert_eq!(
            notice(&json!({"jsonrpc": "2.0", "method": "notify_klippy_ready"})),
            Notice::KlippyReady
        );
        let macro_call = json!({"jsonrpc": "2.0", "method": "rollcall_set_spool",
            "params": {"tool": 1, "spool": "A-12"}});
        assert_eq!(
            notice(&macro_call),
            Notice::SetSpool(json!({"tool": 1, "spool": "A-12"}))
        );
        assert_eq!(
            notice(&json!({"jsonrpc": "2.0", "method": "notify_proc_stat_update", "params": [{}]})),
            Notice::Nothing
        );
    }
}
