//! An MCP server (Model Context Protocol, Streamable HTTP) at `/api/mcp`, so
//! an AI assistant can look at your inventory: spools, prints, usage,
//! printers and dryers. Changing anything (logging a print, setting what's
//! left, picking a print's spool, starting or ending a dry) needs **Allow
//! changes** in Settings, which is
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
    repo::{activity, dryers, drying, lookups, prints, scale, settings, spools, stats},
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
            "list_dryers",
            "List dryers",
            "Filament dryers, each with every slot and the spool drying in it (id, label code, name, grams left), the temperature, when it started, when it ends and the minutes left. A slot with no spool is empty; a dryer with nothing in it is idle. A dry with no end runs until someone stops it; done means its time is up but it hasn't been ended yet. Asked for every dryer, no_dryer lists the account's own spools drying in no dryer, as GET /api/spools/drying does (a shared spool drying in none is left out).",
            json!({
                "dryer": { "type": "string", "description": "Only this dryer, by id or name" }
            }),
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
        out.push(tool(
            "start_drying",
            "Start drying",
            "Puts spools to dry, as the Dry dialog does: each goes to the Drying status, in a slot of the dryer when one is given (the lowest free slots unless slots says). Temperature and time left out come from each spool's filament (or its material); with no time it dries until someone ends it. until_stopped dries until someone ends it even when the filament has a time.",
            json!({
                "spools": { "type": "array", "items": spool, "minItems": 1, "maxItems": 50 },
                "dryer": { "type": "string", "description": "The dryer's id or name. Left out, the spools dry in no dryer" },
                "slots": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": "The dryer slot for each spool, in the order of spools; spools past the end get the lowest free slots" },
                "temperature_c": { "type": "integer", "minimum": 20, "maximum": 150 },
                "planned_min": { "type": "integer", "minimum": 1, "maximum": 10080, "description": "How long to dry, in minutes. Give this or hours, not both" },
                "hours": { "type": "number", "exclusiveMinimum": 0, "maximum": 168, "description": "How long to dry, in hours" },
                "until_stopped": { "type": "boolean", "description": "No planned time: dry until someone ends it, whatever the filament says. Not with planned_min or hours" },
                "note": { "type": "string" }
            }),
            &["spools"],
            false,
        ));
        out.push(tool(
            "finish_drying",
            "Finish drying",
            "Takes a spool out of the dryer now, or every spool in a dryer: each goes back to Active, with now as when it was last dried.",
            json!({
                "spool": spool,
                "dryer": { "type": "string", "description": "The dryer's id or name, to end everything drying in it" }
            }),
            &[],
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

/// A text argument that may be left out, but isn't anything else.
fn opt_text<'a>(args: &'a Value, key: &str, says: &str) -> Result<Option<&'a str>, Problem> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(_)) => Ok(text_arg(args, key)),
        Some(_) => Err(Problem::Tool(format!("{says}, as text."))),
    }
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

/// A spool by id or label code that the account can see.
async fn named_spool(s: &AppState, me: Uuid, raw: &str) -> Result<Uuid, Problem> {
    let missing = || Problem::Tool(format!("No spool with the id or label code {raw}."));
    let id = match scale::resolve(&s.pool, me, raw).await {
        Err(AppError::NotFound(_)) => return Err(missing()),
        other => other?,
    };
    match spools::access(&s.pool, me, id).await {
        Err(AppError::NotFound(_)) => Err(missing()),
        other => other.map(|_| id).map_err(Into::into),
    }
}

/// One of the account's dryers, by id or name (any case).
async fn named_dryer(s: &AppState, me: Uuid, raw: &str) -> Result<dryers::Dryer, Problem> {
    pick_dryer(dryers::list(&s.pool, me).await?, raw)
}

/// The dryer `raw` names, by id or name (any case), of the account's `all`.
fn pick_dryer(all: Vec<dryers::Dryer>, raw: &str) -> Result<dryers::Dryer, Problem> {
    let by_id = raw.parse::<Uuid>().ok();
    let mut found: Vec<dryers::Dryer> = all
        .iter()
        .filter(|d| Some(d.id) == by_id || d.name.to_lowercase() == raw.to_lowercase())
        .cloned()
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 if all.is_empty() => Err(Problem::Tool(format!(
            "No dryer named {raw}: the account has no dryers."
        ))),
        0 => Err(Problem::Tool(format!(
            "No dryer named {raw}. The dryers are: {}.",
            all.iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
        _ => Err(Problem::Tool(format!(
            "More than one dryer is named {raw}; give its id."
        ))),
    }
}

/// A slot of a dryer and the run in it, if any. `slot` is None for a run
/// with no slot, in a dryer or in none.
fn run_view(
    slot: Option<i32>,
    r: Option<&drying::DryingSession>,
    held: &std::collections::HashMap<Uuid, SpoolView>,
    at: chrono::DateTime<chrono::Utc>,
) -> Value {
    let Some(r) = r else {
        return json!({ "slot": slot, "spool": null });
    };
    let spool = held.get(&r.spool_id);
    json!({
        "slot": slot,
        "spool": {
            "id": r.spool_id,
            "label_code": spool.and_then(|s| s.label_code.clone()),
            "name": r.spool_name,
            "remaining_g": spool.map(|s| s.remaining_weight_g),
        },
        "session_id": r.id,
        "temperature_c": r.temperature_c,
        "planned_min": r.planned_min,
        "started_at": r.started_at,
        "ends_at": r.ends_at,
        // Whole minutes, rounded up, so it says 0 only when it's up.
        "minutes_left": r.ends_at.map(|e| {
            let secs = (e - at).num_seconds().max(0);
            (secs + 59) / 60
        }),
        "done": r.ends_at.is_some_and(|e| e <= at),
        "note": r.note,
    })
}

/// A dryer, with each slot and what is drying in it.
fn dryer_view(
    d: &dryers::Dryer,
    held: &std::collections::HashMap<Uuid, SpoolView>,
    at: chrono::DateTime<chrono::Utc>,
) -> Value {
    let run = |slot: Option<i32>, r: Option<&drying::DryingSession>| run_view(slot, r, held, at);
    let mut slots: Vec<Value> = (1..=d.slots)
        .map(|n| run(Some(n), d.drying.iter().find(|r| r.slot == Some(n))))
        .collect();
    // A run kept from before dryers had slots.
    slots.extend(
        d.drying
            .iter()
            .filter(|r| r.slot.is_none_or(|n| !(1..=d.slots).contains(&n)))
            .map(|r| run(r.slot, Some(r))),
    );
    let used = d
        .drying
        .iter()
        .filter_map(|r| r.slot)
        .filter(|n| (1..=d.slots).contains(n))
        .collect::<std::collections::HashSet<_>>()
        .len();
    json!({
        "id": d.id,
        "name": d.name,
        "model": d.model,
        "slot_count": d.slots,
        "drying": !d.drying.is_empty(),
        "free_slots": d.slots as usize - used,
        "slots": slots,
    })
}

/// A drying session in a few fields.
fn session_brief(r: &drying::DryingSession) -> Value {
    json!({
        "session_id": r.id,
        "spool_id": r.spool_id,
        "spool": r.spool_name,
        "dryer": r.dryer_name,
        "slot": r.slot,
        "temperature_c": r.temperature_c,
        "planned_min": r.planned_min,
        "started_at": r.started_at,
        "ends_at": r.ends_at,
        "ended_at": r.ended_at,
    })
}

/// Notes each spool's change of status in the activity feed, as the
/// drying routes do.
async fn record(s: &AppState, me: Uuid, changed: &[(SpoolView, SpoolView)]) {
    for (before, after) in changed {
        if let Some((action, detail)) = activity::changes(before, after) {
            activity::spool(&s.pool, Some(me), after, action, Some(detail)).await;
        }
    }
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
    let writes = [
        "log_print",
        "set_remaining",
        "pick_print_spool",
        "start_drying",
        "finish_drying",
    ];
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
        "list_dryers" => {
            let mut list = dryers::list(pool, me).await?;
            let one = opt_text(args, "dryer", "dryer is the dryer's id or name")?;
            if let Some(raw) = one {
                list = vec![pick_dryer(list, raw)?];
            }
            // Runs in no dryer, when all the dryers are asked for.
            let loose: Vec<drying::DryingSession> = match one {
                Some(_) => Vec::new(),
                None => drying::running(pool, me)
                    .await?
                    .into_iter()
                    .filter(|r| r.dryer_id.is_none())
                    .collect(),
            };
            let ids: Vec<Uuid> = list
                .iter()
                .flat_map(|d| d.drying.iter().map(|r| r.spool_id))
                .chain(loose.iter().map(|r| r.spool_id))
                .collect();
            let held: std::collections::HashMap<Uuid, SpoolView> =
                spools::get_spools(pool, me, &ids)
                    .await?
                    .into_iter()
                    .map(|sp| (sp.id, sp))
                    .collect();
            let at = chrono::Utc::now();
            let out: Vec<Value> = list.iter().map(|d| dryer_view(d, &held, at)).collect();
            if one.is_some() {
                json!({ "dryers": out })
            } else {
                let loose: Vec<Value> = loose
                    .iter()
                    .map(|r| run_view(None, Some(r), &held, at))
                    .collect();
                json!({ "dryers": out, "no_dryer": loose })
            }
        }
        "start_drying" => {
            let raw: Vec<&str> = match args.get("spools") {
                Some(Value::String(one)) => vec![one.as_str()],
                Some(Value::Array(many)) => many
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .ok_or_else(|| Problem::Tool("spools are ids or label codes".into()))
                    })
                    .collect::<Result<_, _>>()?,
                _ => Vec::new(),
            };
            let raw: Vec<&str> = raw
                .into_iter()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .collect();
            if raw.is_empty() {
                return Err(Problem::Tool("Say which spools to dry.".into()));
            }
            let mut spool_ids = Vec::with_capacity(raw.len());
            for r in raw {
                spool_ids.push(named_spool(s, me, r).await?);
            }
            let dryer = match opt_text(args, "dryer", "dryer is the dryer's id or name")? {
                Some(raw) => Some(named_dryer(s, me, raw).await?.id),
                None => None,
            };
            let slots: Vec<drying::SpoolSlot> = match args.get("slots") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(list)) => {
                    if list.len() > spool_ids.len() {
                        return Err(Problem::Tool("slots has more entries than spools.".into()));
                    }
                    list.iter()
                        .zip(&spool_ids)
                        .filter(|(v, _)| !v.is_null())
                        .map(|(v, id)| {
                            v.as_i64()
                                .and_then(|n| i32::try_from(n).ok())
                                .map(|slot| drying::SpoolSlot {
                                    spool_id: *id,
                                    slot,
                                })
                                .ok_or_else(|| Problem::Tool("slots are slot numbers".into()))
                        })
                        .collect::<Result<_, _>>()?
                }
                Some(_) => {
                    return Err(Problem::Tool(
                        "slots is a list of slot numbers, one for each spool".into(),
                    ));
                }
            };
            let temperature_c = match args.get("temperature_c") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    v.as_f64()
                        .map(f64::round)
                        .filter(|t| (-32768.0..=32767.0).contains(t))
                        .map(|t| t as i16)
                        .ok_or_else(|| Problem::Tool("temperature_c is degrees Celsius".into()))?,
                ),
            };
            let minutes = |key: &str, scale: f64| -> Result<Option<i32>, Problem> {
                match args.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(v) => v
                        .as_f64()
                        .map(|n| (n * scale).round())
                        .filter(|n| (-2e9..=2e9).contains(n))
                        .map(|n| Some(n as i32))
                        .ok_or_else(|| Problem::Tool(format!("{key} must be a number"))),
                }
            };
            let planned_min = match (minutes("planned_min", 1.0)?, minutes("hours", 60.0)?) {
                (Some(_), Some(_)) => {
                    return Err(Problem::Tool("Give planned_min or hours, not both.".into()));
                }
                (m, h) => m.or(h),
            };
            let until_stopped = match args.get("until_stopped") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(Problem::Tool("until_stopped is true or false".into())),
            };
            if until_stopped && planned_min.is_some() {
                return Err(Problem::Tool(
                    "Give planned_min or hours, or until_stopped, not both.".into(),
                ));
            }
            let (sessions, changed) = drying::start(
                pool,
                me,
                drying::StartDrying {
                    spool_ids,
                    temperature_c,
                    planned_min,
                    until_stopped,
                    dryer_id: dryer,
                    slots,
                    note: text_arg(args, "note").map(Into::into),
                },
            )
            .await?;
            record(s, me, &changed).await;
            announce(s, me, "spools").await;
            json!({ "sessions": sessions.iter().map(session_brief).collect::<Vec<_>>() })
        }
        "finish_drying" => {
            let by_dryer = args.get("dryer").is_some_and(|v| !v.is_null());
            let running: Vec<drying::DryingSession> = match (
                opt_text(args, "spool", "spool is the spool's id or label code")?,
                opt_text(args, "dryer", "dryer is the dryer's id or name")?,
            ) {
                (Some(raw), None) => {
                    let id = named_spool(s, me, raw).await?;
                    let history = drying::for_spool(pool, me, id).await?;
                    let open: Vec<_> = history
                        .sessions
                        .into_iter()
                        .filter(|r| r.ended_at.is_none())
                        .collect();
                    if open.is_empty() {
                        return Err(Problem::Tool(format!("{raw} isn't drying.")));
                    }
                    open
                }
                (None, Some(raw)) => {
                    let dryer = named_dryer(s, me, raw).await?;
                    if dryer.drying.is_empty() {
                        return Err(Problem::Tool(format!(
                            "Nothing is drying in {}.",
                            dryer.name
                        )));
                    }
                    dryer.drying
                }
                _ => {
                    return Err(Problem::Tool(
                        "Say which to end: a spool or a dryer, not both.".into(),
                    ));
                }
            };
            // Checked first, so a spool the account may only view, or can't
            // see any more, stops the lot before any of them ends. For a
            // dryer the refusal names the spool, and with several says the
            // others can still be ended one by one.
            let several = running.len() > 1;
            for r in &running {
                match spools::require_edit(pool, me, r.spool_id).await {
                    Ok(_) => {}
                    Err(e) if by_dryer => {
                        let why = match e {
                            AppError::NotFound(_) => {
                                "it isn't shared with you any more, so only its owner can end it."
                                    .into()
                            }
                            e => e.to_string(),
                        };
                        let rest = if several {
                            " Nothing was ended; end the other spools one at a time with spool."
                        } else {
                            ""
                        };
                        return Err(Problem::Tool(format!("{}: {why}{rest}", r.spool_name)));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            let mut ended = Vec::with_capacity(running.len());
            for r in running {
                match drying::end(pool, me, r.id).await {
                    Ok((session, changed)) => {
                        record(s, me, changed.as_slice()).await;
                        ended.push(session_brief(&session));
                    }
                    Err(e) => {
                        // Those already ended still tell open pages.
                        if !ended.is_empty() {
                            announce(s, me, "spools").await;
                        }
                        return Err(e.into());
                    }
                }
            }
            announce(s, me, "spools").await;
            json!({ "ended": ended })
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
