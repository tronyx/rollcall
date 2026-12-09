//! An MCP server (Model Context Protocol, Streamable HTTP) at `/api/mcp`, so
//! an AI assistant can look at your inventory: spools, prints, usage and
//! printers. Changing anything (logging a print, setting what's left,
//! picking a print's spool) needs **Allow changes** in Settings, which is
//! off until you turn it on. It signs in like the API, with a token, and
//! does no more than the token may: a `read` token's assistant, or a
//! view-only account's, is never offered the tools that change things and
//! is refused if it calls one, whatever the setting says.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    error::{AppError, AppResult},
    events::{Change, audience},
    models::{
        AssignSlot, PrintFilter, SpoolFilter, SpoolStatus, SpoolView, WeightAdjustment,
        WeightEventKind,
    },
    repo::{lookups, prints, scale, settings, spools, stats},
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "MCP",
        OpenApiRouter::default()
            // No server-sent stream, so GET and DELETE only say so (405).
            // They do nothing worth describing; `handle` is the server.
            .routes(routes!(handle).map(|r| r.get(no_stream).delete(no_stream)))
            .routes(routes!(show_settings, save_settings)),
    )
}

/// No server-sent stream: every answer comes back on its POST.
async fn no_stream() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

#[derive(Serialize, Deserialize, utoipa::ToSchema)]
pub struct McpSettings {
    /// Assistants may change things, not just look.
    pub write: bool,
}

#[utoipa::path(
    get,
    path = "/mcp/settings",
    summary = "Your MCP server settings",
    responses((status = 200, body = McpSettings)),
)]
async fn show_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<McpSettings>> {
    Ok(Json(McpSettings {
        write: settings::mcp_write(&s.pool, me.id).await?,
    }))
}

#[utoipa::path(
    put,
    path = "/mcp/settings",
    summary = "Change your MCP server settings",
    responses((status = 200, body = McpSettings)),
)]
async fn save_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<McpSettings>,
) -> AppResult<Json<McpSettings>> {
    settings::set_mcp_write(&s.pool, me.id, body.write).await?;
    Ok(Json(body))
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

fn reply(id: Value, result: Value) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn fail(id: Value, code: i32, message: &str) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
        .into_response()
}

#[utoipa::path(
    post,
    path = "/mcp",
    summary = "The MCP server, for AI assistants",
    description = "Every MCP call is a POST, so a `read` token and a view-only account get through here too; the tools that change something refuse them.",
    request_body(content = Object, description = "A JSON-RPC 2.0 request or notification, as the Model Context Protocol defines it."),
    responses(
        (status = 200, description = "The JSON-RPC answer.", body = Object),
        (status = 202, description = "A notification was taken; there is nothing to answer."),
    ),
    security(("session" = ["read"]), ("token" = ["read"])),
)]
async fn handle(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    _headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Ok(req) = serde_json::from_slice::<Request>(&body) else {
        return fail(
            Value::Null,
            -32700,
            "parse error: send one JSON-RPC request",
        );
    };
    // A notification has no id and gets no answer.
    let Some(id) = req.id else {
        return StatusCode::ACCEPTED.into_response();
    };
    match req.method.as_str() {
        "initialize" => {
            let asked = req.params["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOLS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&PROTOCOLS[0]);
            reply(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "rollcall", "title": "Rollcall", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Rollcall is a 3D printer filament inventory. Weights are grams of filament left on a spool, without the spool itself. Spools can be named by id or label code."
                }),
            )
        }
        "ping" => reply(id, json!({})),
        "tools/list" => {
            // The tools that change things are listed only when this
            // request could use them: a view-only account or a read-only
            // token never can, whatever the setting says.
            let write =
                rights.can_write() && settings::mcp_write(&s.pool, me.id).await.unwrap_or(false);
            reply(id, json!({ "tools": tools(write) }))
        }
        "tools/call" => {
            let name = req.params["name"].as_str().unwrap_or("").to_string();
            let args = req.params.get("arguments").cloned().unwrap_or(json!({}));
            let result = call(&s, me.id, rights, &name, &args).await;
            match result {
                Ok(v) => reply(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }],
                        "structuredContent": if v.is_object() { v.clone() } else { json!({ "result": v }) },
                        "isError": false
                    }),
                ),
                Err(Problem::Unknown) => fail(id, -32602, &format!("unknown tool {name}")),
                Err(Problem::Tool(msg)) => reply(
                    id,
                    json!({ "content": [{ "type": "text", "text": msg }], "isError": true }),
                ),
            }
        }
        _ => fail(id, -32601, "method not found"),
    }
}

enum Problem {
    Unknown,
    /// Told to the model, which can try again.
    Tool(String),
}

impl From<AppError> for Problem {
    fn from(e: AppError) -> Self {
        Self::Tool(e.to_string())
    }
}

fn tool(
    name: &str,
    title: &str,
    description: &str,
    props: Value,
    required: &[&str],
    read_only: bool,
) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": props, "required": required },
        "annotations": { "readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false }
    })
}

fn tools(write: bool) -> Vec<Value> {
    let spool = json!({ "type": "string", "description": "The spool's id or label code" });
    let mut out = vec![
        tool(
            "search_spools",
            "Search spools",
            "Find spools in the inventory. With no arguments, lists every spool that isn't empty.",
            json!({
                "query": { "type": "string", "description": "Words to match, all of them, in brand, material, color, product, label code, lot number, notes or location" },
                "material": { "type": "string", "description": "Material family, like PLA or PETG (PETG also finds PCTG and PET-CF). Installs add their own materials, so any code in use works" },
                "color": { "type": "string", "description": "Part of a color name" },
                "finish": { "type": "string", "enum": ["matte", "glossy", "silk", "translucent", "sparkle", "glow", "marble", "wood", "carbon"], "description": "How the filament looks printed" },
                "status": { "type": "string", "enum": ["sealed", "active", "drying", "empty", "archived"] },
                "low_stock": { "type": "boolean", "description": "Only spools under the low-stock weight" },
                "needs_drying": { "type": "boolean", "description": "Only open spools due for drying" },
                "include_empty": { "type": "boolean", "description": "Also empty and archived spools" }
            }),
            &[],
            true,
        ),
        tool(
            "get_spool",
            "Get a spool",
            "One spool in full: filament (material, finish, every color of a multi-color one), temperatures, weights, location, purchase, and its latest weight changes.",
            json!({ "spool": spool }),
            &["spool"],
            true,
        ),
        tool(
            "inventory_summary",
            "Inventory summary",
            "Spool counts, kilograms left, low spools, spools due for drying and prints waiting for a spool.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "usage_stats",
            "Filament usage",
            "What prints used over the last months: totals, by month, material, brand, printer and project, with cost and failed-print waste. Costs are what each print cost when it was logged. other_grams and other_costs are filament that left spools without a logged print (weigh-ins, quick deducts, new remaining weights), counted apart from grams and costs. Months are UTC months unless utc_offset_minutes says where the person's clock is.",
            json!({
                "months": { "type": "integer", "minimum": 1, "maximum": 120, "default": 12 },
                "utc_offset_minutes": { "type": "integer", "minimum": -840, "maximum": 840, "default": 0, "description": "Minutes the person's clock is ahead of UTC (behind is negative), so months start at their midnight" }
            }),
            &[],
            true,
        ),
        tool(
            "list_prints",
            "List prints",
            "Recent prints with the filament each used and the spool it came from.",
            json!({
                "pending": { "type": "boolean", "description": "Only prints with a filament still waiting for a spool" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
            }),
            &[],
            true,
        ),
        tool(
            "list_printers",
            "List printers",
            "Printers, whether each is connected and printing, what a printer reports as wrong with it (faults), the nozzles of a printer with more than one tool (extra_nozzles), and the spool in each of its filament slots, with the slot's name (like \"AMS 2 · slot 3\") and the percent the AMS says is left where the printer reports them.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "list_locations",
            "List locations",
            "Where spools are kept: dry boxes, shelves, AMS units and so on, with the newest humidity reading of the ones that have a hygrometer.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "reorder_list",
            "What to reorder",
            "The shopping list: filaments with fewer spools left than the person keeps, and filaments that run out soon at the pace they are used (grams a day from the last 30 and 90 days), each with the reason. Also how many days every filament and material in use will last.",
            json!({}),
            &[],
            true,
        ),
    ];
    if write {
        out.push(tool(
            "log_print",
            "Log a print",
            "Takes the grams a print used from a spool, and lists it with the prints. More than the spool has left uses it up (it shows as empty); more than the spool ever held is refused as a slip.",
            json!({
                "spool": spool,
                "grams": { "type": "number", "exclusiveMinimum": 0 },
                "name": { "type": "string", "description": "What was printed" }
            }),
            &["spool", "grams"],
            false,
        ));
        out.push(tool(
            "set_remaining",
            "Set what's left",
            "Sets the grams of filament left on a spool, without the spool itself, as a correction in its history.",
            json!({
                "spool": spool,
                "grams": { "type": "number", "minimum": 0 },
                "note": { "type": "string" }
            }),
            &["spool", "grams"],
            false,
        ));
        out.push(tool(
            "pick_print_spool",
            "Pick a print's spool",
            "For a print waiting for a spool: takes that filament's grams from the given spool.",
            json!({
                "print_id": { "type": "string" },
                "slot": { "type": "integer", "description": "The filament's slot number in the print" },
                "spool": spool
            }),
            &["print_id", "slot", "spool"],
            false,
        ));
    }
    out
}

/// A spool in a few fields, for lists.
fn brief(s: &SpoolView) -> Value {
    json!({
        "id": s.id,
        "label_code": s.label_code,
        "brand": s.brand_name,
        "product": s.product_name,
        "material": s.material_code,
        "color": s.color_name,
        "color_hex": s.color_hex,
        "color_hexes": s.color_hexes,
        "finish": s.finish.map(|f| f.as_str()),
        "status": s.status.as_str(),
        "remaining_g": s.remaining_weight_g,
        "remaining_pct": s.remaining_pct,
        "remaining_m": s.remaining_length_m,
        "spools": s.spools_left,
        "location": s.location_name,
        "low_stock": s.is_low_stock,
        "needs_drying": s.needs_drying,
        "abrasive": s.is_abrasive,
        "owner": s.owner_username,
    })
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn grams_arg(args: &Value, key: &str) -> Result<Decimal, Problem> {
    args.get(key)
        .and_then(|v| v.as_f64())
        .and_then(Decimal::from_f64_retain)
        .map(|d| d.round_dp(1))
        .ok_or_else(|| Problem::Tool(format!("{key} must be a number of grams")))
}

async fn spool_arg(s: &AppState, me: Uuid, args: &Value) -> Result<Uuid, Problem> {
    let raw = text_arg(args, "spool").ok_or_else(|| Problem::Tool("say which spool".into()))?;
    Ok(scale::resolve(&s.pool, me, raw).await?)
}

/// Tells open pages about a change made here.
async fn announce(s: &AppState, me: Uuid, topic: &str) {
    if let Ok(users) = audience(&s.pool, me).await {
        s.events.send(Change {
            topic: topic.into(),
            client: None,
            users,
        });
    }
}

async fn call(
    s: &AppState,
    me: Uuid,
    rights: Rights,
    name: &str,
    args: &Value,
) -> Result<Value, Problem> {
    let writes = ["log_print", "set_remaining", "pick_print_spool"];
    // Every MCP call is a POST, so the check on reading and writing that
    // other requests get by their method is made here, by the tool.
    if writes.contains(&name) && !rights.can_write() {
        return Err(rights.refusal().into());
    }
    if writes.contains(&name) && !settings::mcp_write(&s.pool, me).await? {
        return Err(Problem::Tool(
            "Changes are off for AI assistants. The account can allow them under Settings › AI assistants.".into(),
        ));
    }
    let pool = &s.pool;
    Ok(match name {
        "search_spools" => {
            let status = text_arg(args, "status")
                .map(|v| v.parse::<SpoolStatus>())
                .transpose()
                .map_err(Problem::Tool)?;
            let f = SpoolFilter {
                q: text_arg(args, "query").map(Into::into),
                material_family: text_arg(args, "material")
                    .map(str::to_uppercase)
                    .into_iter()
                    .collect(),
                color: text_arg(args, "color").map(Into::into),
                finish: text_arg(args, "finish")
                    .map(|v| v.parse::<crate::models::Finish>())
                    .transpose()
                    .map_err(|_| {
                        Problem::Tool(
                            "finish is one of: matte, glossy, silk, translucent, sparkle, glow, \
                             marble, wood, carbon"
                                .into(),
                        )
                    })?
                    .into_iter()
                    .collect(),
                low_stock: args["low_stock"].as_bool().unwrap_or(false),
                include_empty: args["include_empty"].as_bool().unwrap_or(false)
                    || matches!(status, Some(SpoolStatus::Empty | SpoolStatus::Archived)),
                status: status.into_iter().collect(),
                ..Default::default()
            };
            let dry = args["needs_drying"].as_bool().unwrap_or(false);
            let list: Vec<Value> = spools::list_spools(pool, me, &f)
                .await?
                .iter()
                .filter(|s| !dry || s.needs_drying)
                .map(brief)
                .collect();
            json!({ "count": list.len(), "spools": list })
        }
        "get_spool" => {
            let id = spool_arg(s, me, args).await?;
            let spool = spools::get_spool(pool, me, id).await?;
            let history = spools::weight_history(pool, me, id, 10).await?;
            json!({ "spool": spool, "recent_weight_changes": history })
        }
        "inventory_summary" => {
            let st = stats::inventory_stats(pool, me).await?;
            let mine = spools::list_spools(pool, me, &SpoolFilter::default()).await?;
            let waiting = prints::list(
                pool,
                me,
                &PrintFilter {
                    pending: true,
                    project_id: None,
                    model_id: None,
                    limit: Some(500),
                },
            )
            .await?
            .len();
            json!({
                "stats": st,
                "spools_due_for_drying": mine.iter().filter(|s| s.needs_drying).count(),
                "prints_waiting_for_a_spool": waiting,
            })
        }
        "usage_stats" => {
            let months = args["months"].as_u64().unwrap_or(12).clamp(1, 120) as u32;
            let tz = args["utc_offset_minutes"]
                .as_i64()
                .map_or(Some(0), |m| i32::try_from(m).ok())
                .and_then(|m| stats::clock(m).ok())
                .ok_or_else(|| {
                    Problem::Tool("utc_offset_minutes must be from -840 to 840".into())
                })?;
            serde_json::to_value(stats::usage(pool, me, months, tz).await?).unwrap_or_default()
        }
        "list_prints" => {
            let list = prints::list(
                pool,
                me,
                &PrintFilter {
                    pending: args["pending"].as_bool().unwrap_or(false),
                    project_id: None,
                    model_id: None,
                    limit: Some(args["limit"].as_i64().unwrap_or(20).clamp(1, 100)),
                },
            )
            .await?;
            json!({ "prints": list })
        }
        "list_printers" => {
            let printers = settings::list_printers(pool, me).await?;
            // One read each for the connections, the slots and the spools
            // in them, however many printers there are.
            let connected: std::collections::HashSet<Uuid> =
                crate::repo::connections::list(pool, me)
                    .await?
                    .into_iter()
                    .map(|c| c.printer_id)
                    .collect();
            let mut slots = crate::repo::connections::all_slots(pool, me).await?;
            let ids: Vec<Uuid> = slots.values().flatten().map(|sl| sl.spool_id).collect();
            let held: std::collections::HashMap<Uuid, _> = spools::get_spools(pool, me, &ids)
                .await?
                .into_iter()
                .map(|sp| (sp.id, sp))
                .collect();
            let mut out = Vec::new();
            for p in printers {
                let (live, slots) = if connected.contains(&p.id) {
                    (
                        Some(s.printers.live(p.id).await),
                        slots.remove(&p.id).unwrap_or_default(),
                    )
                } else {
                    (None, Vec::new())
                };
                let loaded: Vec<Value> = slots
                    .iter()
                    .map(|sl| {
                        let tray = live
                            .as_ref()
                            .and_then(|l| l.trays.iter().find(|t| t.slot == sl.slot));
                        json!({
                            "slot": sl.slot,
                            "label": tray.map(|t| t.label.clone()),
                            "remain_pct": tray.and_then(|t| t.remain_pct),
                            "spool": held.get(&sl.spool_id).map(brief),
                        })
                    })
                    .collect();
                out.push(json!({
                    "id": p.id,
                    "name": p.name,
                    "model": p.model,
                    "nozzle_diameter_mm": p.nozzle_diameter_mm,
                    "hardened_nozzle": p.hardened_nozzle,
                    "extra_nozzles": p.extra_nozzles,
                    "faults": live.as_ref().map(|l| l.faults.clone()).unwrap_or_default(),
                    "connected": live.as_ref().map(|l| l.state),
                    "print_state": live.as_ref().and_then(|l| l.print_state.clone()),
                    "job": live.as_ref().and_then(|l| l.job.clone()),
                    "progress": live.as_ref().and_then(|l| l.progress),
                    "slots": loaded,
                }));
            }
            json!({ "printers": out })
        }
        "list_locations" => {
            json!({
                "locations": lookups::list_locations(pool, me).await?,
                "humidity": crate::repo::humidity::by_location(pool, me).await?,
            })
        }
        "reorder_list" => {
            let outlook = crate::repo::reorder::outlook(pool, me).await?;
            json!({
                "to_reorder": crate::repo::reorder::list(pool, me).await?,
                "warn_days_ahead": outlook.days_ahead,
                "filaments_in_use": outlook.filaments,
                "materials_in_use": outlook.materials,
            })
        }
        "log_print" => {
            let id = spool_arg(s, me, args).await?;
            let grams = grams_arg(args, "grams")?;
            if grams <= Decimal::ZERO {
                return Err(Problem::Tool("grams must be more than 0".into()));
            }
            let change = prints::log_by_hand(
                pool,
                me,
                id,
                &WeightAdjustment {
                    kind: WeightEventKind::Print,
                    delta_g: Some(-grams),
                    gross_reading_g: None,
                    print_name: text_arg(args, "name").map(Into::into),
                    note: Some("From an AI assistant".into()),
                    undoes: None,
                    allow_empty: None,
                    measured: Default::default(),
                },
            )
            .await?;
            announce(s, me, "spools").await;
            announce(s, me, "prints").await;
            json!({ "spool": brief(&change.spool), "event": change.event })
        }
        "set_remaining" => {
            let id = spool_arg(s, me, args).await?;
            let grams = grams_arg(args, "grams")?;
            if grams < Decimal::ZERO {
                return Err(Problem::Tool("grams can't be negative".into()));
            }
            let spool = spools::get_spool(pool, me, id).await?;
            let change = spools::adjust_weight(
                pool,
                me,
                id,
                WeightAdjustment {
                    kind: WeightEventKind::Correction,
                    delta_g: Some(grams - spool.remaining_weight_g),
                    gross_reading_g: None,
                    print_name: None,
                    note: Some(
                        text_arg(args, "note")
                            .unwrap_or("From an AI assistant")
                            .chars()
                            .take(500)
                            .collect(),
                    ),
                    undoes: None,
                    allow_empty: None,
                    measured: Default::default(),
                },
            )
            .await?;
            announce(s, me, "spools").await;
            json!({ "spool": brief(&change.spool), "event": change.event })
        }
        "pick_print_spool" => {
            let print: Uuid = text_arg(args, "print_id")
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| Problem::Tool("print_id is the print's id".into()))?;
            let slot = args["slot"]
                .as_i64()
                .and_then(|v| i16::try_from(v).ok())
                .ok_or_else(|| Problem::Tool("slot is the filament's slot number".into()))?;
            let id = spool_arg(s, me, args).await?;
            let p = prints::assign(
                pool,
                me,
                print,
                slot,
                AssignSlot {
                    spool_id: Some(id),
                    skip: false,
                    remember: Some(true),
                    grams: None,
                    allow_empty: None,
                },
            )
            .await?;
            announce(s, me, "spools").await;
            announce(s, me, "prints").await;
            json!({ "print": p })
        }
        _ => return Err(Problem::Unknown),
    })
}
