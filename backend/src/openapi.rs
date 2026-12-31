//! The OpenAPI description of the API, made from the code.
//!
//! Every handler carries a `#[utoipa::path]`, and a route file registers
//! its handlers with `routes!`, which takes the method and the address
//! from that description. So a route cannot exist without one, and the two
//! cannot disagree. What the handler's description leaves out is filled in
//! here from where the route sits: who may call it, the paging headers and
//! the shape of an error.
//!
//! The document is served at `GET /api/openapi.json`, printed by
//! `rollcall openapi` and kept in `docs/openapi.json`, which a test holds
//! to what the code says. The frontend's types are generated from it.

use crate::AppState;
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, sync::LazyLock};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;

/// The name of the session-cookie way of signing in, in the document.
pub const SESSION: &str = "session";
/// The name of the API-token way of signing in, in the document.
pub const TOKEN: &str = "token";
/// The name of a Rollcall Connector's key, in the document: what the Rollcall
/// Connector's tunnel takes, and nothing else does. Written on that handler:
/// `security(("connector" = []))`.
pub const CONNECTOR: &str = "connector";

/// What a caller must be allowed to do, as the document's security
/// requirements name it.
const READ: &str = "read";
const WRITE: &str = "write";
/// Written on admin-only handlers: `security(("session" = ["admin"]),
/// ("token" = ["admin"]))`.
pub const ADMIN: &str = "admin";

const METHODS: [&str; 5] = ["get", "put", "post", "delete", "patch"];

/// The body of every error: `{"error":{"code":...,"message":...}}`.
#[derive(ToSchema)]
#[allow(dead_code)]
pub struct ApiError {
    error: ApiErrorDetail,
}

#[derive(ToSchema)]
#[allow(dead_code)]
pub struct ApiErrorDetail {
    /// What went wrong, for a program: `not_found`, `bad_request`,
    /// `validation_failed`, `conflict`, `unauthorized`, `forbidden`,
    /// `view_only`, `token_scope`, `payload_too_large`, `unavailable`,
    /// `internal` and a few that belong to one request (`would_empty`,
    /// `password_needed`, ...).
    code: String,
    /// What went wrong, in words for a person.
    message: String,
}

/// A file as it is: a picture, a model file, a backup, a CSV.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code)]
pub struct File(Vec<u8>);

/// Names the area (the document's tag) every route of `router` belongs to.
pub fn area(tag: &str, mut router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    for item in router.get_openapi_mut().paths.paths.values_mut() {
        for op in [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.patch,
        ]
        .into_iter()
        .flatten()
        {
            op.tags = Some(vec![tag.to_string()]);
            // Handlers are named for what they do within their file
            // (`list`, `create`), so the area goes in front.
            let name = op.operation_id.take().unwrap_or_default();
            op.operation_id = Some(format!("{}_{name}", slug(tag)));
        }
    }
    router
}

/// `Tuned settings` as `tuned_settings`.
fn slug(tag: &str) -> String {
    tag.chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '_',
        })
        .collect()
}

const ABOUT: &str = "\
Rollcall's own API: everything the web app does goes through it.

**Signing in.** Every address except the few marked as open needs an account: \
either the `rollcall_session` cookie that `POST /api/auth/login` sets, or an API \
token (made under Settings › Your account) sent as `Authorization: Bearer <token>`. \
A browser request that changes something must come from Rollcall's own pages \
(same origin); a token has no such rule.

**What a caller may do** is written on each operation as `read`, `write` or \
`admin`. An account's role decides it: a viewer reads, a member also writes, an \
admin does everything. An API token has a scope of its own (`read`, `write` or \
`full`) and never does more than its account: `read` only looks, `write` does \
what a member can, and only an admin's `full` token may use what is marked \
`admin`.

**Errors** all have one shape: `{\"error\":{\"code\":\"...\",\"message\":\"...\"}}`, \
with the HTTP status saying what kind (400 or 422 for a value that isn't right, \
401 not signed in, 403 not allowed, 404 not there, 409 a conflict, 413 too large, \
503 something Rollcall needs isn't answering). A few 409s carry more beside \
`error`, for the app to ask a question with.

**Lists in pages.** Lists that take `limit` and `cursor` answer with the plain \
array as always; `X-Next-Cursor` holds the `cursor` for the next page (absent on \
the last one) and `X-Total-Count`, where given, how many there are in all.

Weights are grams, lengths millimetres unless a name says otherwise, money is a \
number in the account's currency, and times are RFC 3339 in UTC.";

/// The document, as JSON with its keys in a fixed order.
pub fn document() -> &'static Value {
    static DOCUMENT: LazyLock<Value> = LazyLock::new(build);
    &DOCUMENT
}

/// The document as `docs/openapi.json` holds it and `rollcall openapi`
/// prints it: indented, and ending with a newline.
pub fn pretty() -> String {
    let mut text = serde_json::to_string_pretty(document()).expect("the document is JSON");
    text.push('\n');
    text
}

fn build() -> Value {
    let (public, protected) = crate::routes::described();
    let public = serde_json::to_value(public.into_openapi()).expect("the document is JSON");
    let protected = serde_json::to_value(protected.into_openapi()).expect("the document is JSON");

    let mut paths = Map::new();
    let mut schemas = Map::new();
    for (mut part, open) in [(public, true), (protected, false)] {
        if let Some(Value::Object(found)) = part.pointer_mut("/components/schemas").map(Value::take)
        {
            schemas.extend(found);
        }
        let Some(Value::Object(found)) = part.pointer_mut("/paths").map(Value::take) else {
            continue;
        };
        for (path, mut item) in found {
            for method in METHODS {
                if let Some(op) = item.get_mut(method) {
                    finish(op, method, open);
                }
            }
            let path = format!("/api{path}");
            match paths.get_mut(&path).and_then(Value::as_object_mut) {
                // One address, some of it open and some not.
                Some(there) => there.extend(item.as_object().cloned().unwrap_or_default()),
                None => {
                    paths.insert(path, item);
                }
            }
        }
    }
    for (name, schema) in [
        ("ApiError", <ApiError as utoipa::PartialSchema>::schema()),
        (
            "ApiErrorDetail",
            <ApiErrorDetail as utoipa::PartialSchema>::schema(),
        ),
        // What a job's `result` holds once a scan of the library folder
        // is done. No operation answers with it directly.
        (
            "LibraryScan",
            <crate::models::LibraryScan as utoipa::PartialSchema>::schema(),
        ),
    ] {
        schemas.insert(
            name.into(),
            serde_json::to_value(schema).expect("a schema is JSON"),
        );
    }
    answers_always_carry_their_fields(&paths, &mut schemas);
    let mut paths = Value::Object(paths);
    let mut schemas = Value::Object(schemas);
    plain_names(&mut paths);
    plain_names(&mut schemas);

    let tags: BTreeSet<&str> = paths
        .as_object()
        .into_iter()
        .flat_map(|paths| paths.values())
        .flat_map(|item| METHODS.iter().filter_map(|m| item.get(*m)))
        .filter_map(|op| op.pointer("/tags/0").and_then(Value::as_str))
        .collect();
    let tags: Vec<Value> = tags.into_iter().map(|t| json!({ "name": t })).collect();

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Rollcall API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": ABOUT,
            "license": { "name": "AGPL-3.0-or-later", "identifier": "AGPL-3.0-or-later" },
        },
        "servers": [{
            "url": "/",
            "description": "Where Rollcall is served. With BASE_PATH set, that comes first \
                            (like /rollcall/api/...).",
        }],
        "tags": tags,
        "paths": paths,
        "components": {
            "schemas": schemas,
            "securitySchemes": {
                SESSION: {
                    "type": "apiKey",
                    "in": "cookie",
                    "name": crate::auth::SESSION_COOKIE,
                    "description": "The cookie signing in sets: on HTTPS at the site's root it \
                                    is named `__Host-rollcall_session` instead. The account's \
                                    role decides what it may do: a viewer `read`, a member \
                                    `write`, an admin `admin`.",
                },
                TOKEN: {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "An API token from Settings › Your account. Its scope \
                                    decides what it may do, within its account's role: \
                                    `read` reads, `write` also changes things, and `full` \
                                    on an admin's account also does what is marked `admin`.",
                },
                CONNECTOR: {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "A Rollcall Connector's key (`rch_` and 64 more characters), \
                                    which the Rollcall Connector program gets once by trading \
                                    its pairing code. It is no account's: it opens the Rollcall \
                                    Connector's tunnel and nothing else.",
                },
            },
            "responses": {
                "Error": {
                    "description": "Anything that went wrong, with the HTTP status saying \
                                    what kind.",
                    "content": { "application/json": {
                        "schema": { "$ref": "#/components/schemas/ApiError" },
                    } },
                },
            },
        },
    })
}

/// What every operation has, from where its route sits rather than from
/// what was written on it.
fn finish(op: &mut Value, method: &str, open: bool) {
    let Some(op) = op.as_object_mut() else { return };

    // Who may call it. Admin-only handlers say so themselves; the rest
    // follows the one rule `auth::Rights::check` applies.
    if open {
        // Outside the sign-in. One that takes a secret of its own all the
        // same (a connector's key) says so itself.
        if !op.contains_key("security") {
            op.insert("security".into(), json!([]));
        }
    } else if !op.contains_key("security") {
        let needs = if method == "get" { READ } else { WRITE };
        op.insert(
            "security".into(),
            json!([{ SESSION: [needs] }, { TOKEN: [needs] }]),
        );
    }

    // A value in an address is there or it isn't; it is never `null`.
    let parameters = op.get_mut("parameters").and_then(Value::as_array_mut);
    for schema in parameters
        .into_iter()
        .flatten()
        .filter_map(|p| p.get_mut("schema"))
    {
        not_null(schema);
    }

    // A list in pages says so in headers.
    let paged = op
        .get("parameters")
        .and_then(Value::as_array)
        .is_some_and(|ps| ps.iter().any(|p| p["name"] == "cursor"));
    if paged && let Some(ok) = op.get_mut("responses").and_then(|r| r.get_mut("200")) {
        ok["headers"] = json!({
            "X-Next-Cursor": {
                "description": "The `cursor` for the next page. Absent on the last page.",
                "schema": { "type": "string" },
            },
            "X-Total-Count": {
                "description": "How many there are in all, where the list counts them.",
                "schema": { "type": "integer" },
            },
        });
    }

    let responses = op.entry("responses").or_insert_with(|| json!({}));
    if let Some(responses) = responses.as_object_mut() {
        // A description is required; most answers need no more than this.
        for (status, response) in responses.iter_mut() {
            let said = response.get("description").and_then(Value::as_str);
            if said.is_none_or(str::is_empty) {
                response["description"] = json!(match status.as_str() {
                    "201" => "Created.",
                    "202" => "Started.",
                    "204" => "Done; nothing to send back.",
                    _ => "OK.",
                });
            }
        }
        responses.insert(
            "default".into(),
            json!({ "$ref": "#/components/responses/Error" }),
        );
    }
}

/// Descriptions come from the code's doc comments, where a name in
/// ``[`brackets`]`` is a link. Here it is only a name.
fn plain_names(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v {
                    Value::String(text) if key == "description" && text.contains("[`") => {
                        *text = text.replace("[`", "`").replace("`]", "`");
                    }
                    other => plain_names(other),
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(plain_names),
        _ => {}
    }
}

/// The schemas reachable from `from`, by `$ref`.
fn reach(from: &Value, schemas: &Map<String, Value>, seen: &mut BTreeSet<String>) {
    match from {
        Value::Object(map) => {
            if let Some(name) = map
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
                && seen.insert(name.to_string())
                && let Some(schema) = schemas.get(name)
            {
                reach(schema, schemas, seen);
            }
            for v in map.values() {
                reach(v, schemas, seen);
            }
        }
        Value::Array(list) => list.iter().for_each(|v| reach(v, schemas, seen)),
        _ => {}
    }
}

/// Takes `null` out of what a schema allows.
fn not_null(schema: &mut Value) {
    match schema.get_mut("type") {
        Some(Value::Array(types)) => {
            types.retain(|t| t != "null");
            if let [only] = types.as_slice() {
                schema["type"] = only.clone();
            }
        }
        _ => {
            for key in ["oneOf", "anyOf"] {
                let Some(alts) = schema.get_mut(key).and_then(Value::as_array_mut) else {
                    continue;
                };
                alts.retain(|a| a.get("type").is_none_or(|t| t != "null"));
                if let [only] = alts.as_slice() {
                    *schema = only.clone();
                    return;
                }
            }
        }
    }
}

/// Whether a property's schema allows `null`. One that allows anything
/// does.
fn nullable(schema: &Value) -> bool {
    if schema.as_object().is_some_and(|o| {
        !["type", "$ref", "oneOf", "anyOf", "allOf"]
            .iter()
            .any(|k| o.contains_key(*k))
    }) {
        return true;
    }
    let has_null = |t: &Value| match t {
        Value::String(s) => s == "null",
        Value::Array(list) => list.iter().any(|s| s == "null"),
        _ => false,
    };
    schema.get("type").is_some_and(has_null)
        || ["oneOf", "anyOf"].iter().any(|k| {
            schema
                .get(*k)
                .and_then(Value::as_array)
                .is_some_and(|alts| alts.iter().any(|a| a.get("type").is_some_and(has_null)))
        })
}

/// An answer always carries its fields: one that has no value is `null`,
/// not left out. The derive can't know a type is only ever sent, so it
/// marks every `Option` as a field that may be missing, which is right for
/// a request and wrong for an answer. Here the schemas that only answers
/// use get their nullable fields marked as always there. (A field an
/// answer does leave out is not nullable in its schema, so it is not
/// touched.)
fn answers_always_carry_their_fields(paths: &Map<String, Value>, schemas: &mut Map<String, Value>) {
    let mut sent = BTreeSet::new();
    let mut received = BTreeSet::new();
    for item in paths.values() {
        for op in METHODS.iter().filter_map(|m| item.get(*m)) {
            if let Some(r) = op.get("responses") {
                reach(r, schemas, &mut sent);
            }
            for key in ["requestBody", "parameters"] {
                if let Some(r) = op.get(key) {
                    reach(r, schemas, &mut received);
                }
            }
        }
    }
    for name in sent.difference(&received) {
        let Some(mut schema) = schemas.get(name).cloned() else {
            continue;
        };
        // A type that is also sent in requests, flattened into this
        // answer: the answer gets its own copy of those fields, so they
        // can be marked without touching what a request may leave out.
        for part in schema
            .get_mut("allOf")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let flattened = part
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
                .filter(|n| received.contains(*n))
                .and_then(|n| schemas.get(n));
            if let Some(flattened) = flattened {
                *part = flattened.clone();
            }
        }
        always_there(&mut schema);
        schemas.insert(name.clone(), schema);
    }
}

/// Marks the nullable properties of `schema`, and of the parts it is put
/// together from, as always there.
fn always_there(schema: &mut Value) {
    let Some(schema) = schema.as_object_mut() else {
        return;
    };
    for key in ["allOf", "oneOf", "anyOf"] {
        for part in schema
            .get_mut(key)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            always_there(part);
        }
    }
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let mut required: BTreeSet<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    required.extend(
        props
            .iter()
            .filter(|(_, p)| nullable(p))
            .map(|(k, _)| k.as_str()),
    );
    if !required.is_empty() {
        let required = json!(required);
        schema.insert("required".into(), required);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operations() -> impl Iterator<Item = (&'static String, &'static str, &'static Value)> {
        let paths = document()["paths"].as_object().expect("paths");
        paths.iter().flat_map(|(path, item)| {
            METHODS
                .iter()
                .filter_map(move |m| item.get(*m).map(|op| (path, *m, op)))
        })
    }

    fn refs(from: &Value, into: &mut BTreeSet<String>) {
        match from {
            Value::Object(map) => {
                if let Some(r) = map.get("$ref").and_then(Value::as_str) {
                    into.insert(r.to_string());
                }
                map.values().for_each(|v| refs(v, into));
            }
            Value::Array(list) => list.iter().for_each(|v| refs(v, into)),
            _ => {}
        }
    }

    #[test]
    fn every_operation_is_described_in_full() {
        let mut ids = BTreeSet::new();
        let mut count = 0;
        for (path, method, op) in operations() {
            count += 1;
            let at = format!("{method} {path}");
            let text = |key: &str| op[key].as_str().unwrap_or_default();
            assert!(!text("summary").is_empty(), "{at} has no summary");
            assert!(
                !text("summary").ends_with('.') && !text("summary").contains('\u{2014}'),
                "{at}: a summary is one plain line"
            );
            assert!(op["tags"][0].is_string(), "{at} has no area");
            assert!(
                ids.insert(text("operationId").to_string()),
                "{at}: two operations are named {}",
                text("operationId")
            );
            assert!(
                op["security"].is_array(),
                "{at} doesn't say who may call it"
            );
            let responses = op["responses"].as_object().expect("responses");
            assert!(
                // A WebSocket's is 101: the connection is the answer.
                responses.keys().any(|s| s.starts_with('2') || s == "101"),
                "{at} has no answer for when it works"
            );
            assert_eq!(
                responses["default"]["$ref"], "#/components/responses/Error",
                "{at}"
            );
            for (status, r) in responses.iter().filter(|(s, _)| *s != "default") {
                assert!(r["description"].is_string(), "{at} {status}");
            }
            // Every `{name}` of the address is a described parameter.
            for name in path.split('/').filter_map(|p| p.strip_prefix('{')) {
                let name = name.trim_end_matches('}');
                let found = op["parameters"]
                    .as_array()
                    .is_some_and(|ps| ps.iter().any(|p| p["in"] == "path" && p["name"] == name));
                assert!(found, "{at}: {{{name}}} isn't described");
            }
        }
        assert!(count > 150, "only {count} operations");
    }

    /// A schema the document points at is in it. (One that is only a
    /// parameter's type isn't collected by itself: mark the field
    /// `#[param(inline)]`.)
    #[test]
    fn every_reference_leads_somewhere() {
        let mut found = BTreeSet::new();
        refs(document(), &mut found);
        for r in found {
            let pointer = r
                .strip_prefix('#')
                .expect("a reference within the document");
            assert!(
                document().pointer(pointer).is_some(),
                "{r} is referred to and isn't in the document"
            );
        }
    }

    /// A list in pages has its headers, and who may call follows the
    /// method unless a handler says otherwise.
    #[test]
    fn what_follows_from_the_route_is_filled_in() {
        let doc = document();
        let spools = &doc["paths"]["/api/spools"];
        assert!(spools["get"]["responses"]["200"]["headers"]["X-Next-Cursor"].is_object());
        assert_eq!(
            spools["get"]["security"],
            json!([{ "session": ["read"] }, { "token": ["read"] }])
        );
        assert_eq!(
            spools["post"]["security"],
            json!([{ "session": ["write"] }, { "token": ["write"] }])
        );
        assert!(spools["post"]["responses"]["200"]["headers"].is_null());
        assert_eq!(
            doc["paths"]["/api/users"]["get"]["security"],
            json!([{ "session": ["admin"] }, { "token": ["admin"] }])
        );
        assert_eq!(doc["paths"]["/api/health"]["get"]["security"], json!([]));
        assert_eq!(
            doc["paths"]["/api/auth/login"]["post"]["security"],
            json!([])
        );
        // An answer always has its fields; a request may leave them out.
        let schemas = &doc["components"]["schemas"];
        let has = |schema: &str, field: &str| {
            schemas[schema]["required"]
                .as_array()
                .is_some_and(|r| r.iter().any(|f| f == field))
        };
        assert!(has("SpoolView", "location_id"));
        assert!(!has("UpdateSpool", "location_id"));
        // A query value is never null.
        let q = spools["get"]["parameters"]
            .as_array()
            .and_then(|ps| ps.iter().find(|p| p["name"] == "q"))
            .expect("q");
        assert_eq!(q["schema"]["type"], "string");
    }

    fn sources(dir: &std::path::Path, into: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                into.push((path.display().to_string(), text));
            }
        }
    }

    /// Routes are registered with `routes!`, which takes the address from
    /// the handler's description. A plain `route` call has none, so a new one
    /// fails here. The ones allowed: `/metrics` (for Prometheus, outside
    /// `/api`), two in a unit test of `routes/mod.rs`, and the
    /// Spoolman-compatible API in `spoolman/mod.rs`, which is Spoolman's API
    /// rather than Rollcall's and is described in `docs/printers.md`.
    #[test]
    fn no_route_is_registered_without_a_description() {
        let mut files = Vec::new();
        sources(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            &mut files,
        );
        assert!(files.len() > 50);
        // Put together so this file doesn't count itself.
        let plain = [".", "route("].concat();
        let service = [".", "route_service("].concat();
        for (path, text) in &files {
            let found = text.matches(&plain).count() + text.matches(&service).count();
            let path_fwd = path.replace('\\', "/");
            let allowed = if path_fwd.ends_with("routes/mod.rs") {
                3
            } else if path_fwd.ends_with("src/spoolman/mod.rs") {
                16
            } else {
                0
            };
            assert_eq!(
                found, allowed,
                "{path} registers a route with a plain route call: give the handler a \
                 #[utoipa::path] and register it with .routes(routes!(...)) instead"
            );
        }
    }

    /// The type inside the first `name<...>` of `text`.
    fn inside<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        let start = text.find(name)? + name.len();
        let mut depth = 1;
        for (at, c) in text[start..].char_indices() {
            match c {
                '<' => depth += 1,
                '>' if text[..start + at].ends_with('-') => {}
                '>' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(&text[start..start + at]);
            }
        }
        None
    }

    /// What a description says by hand is held to the handler under it:
    /// the type of the JSON it answers with, and the query type it takes.
    /// (The address, the method, the `{...}` parts and a JSON body are read
    /// from the handler by the macro, so they need no check.)
    #[test]
    fn a_description_says_what_its_handler_takes_and_answers() {
        let mut files = Vec::new();
        sources(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            &mut files,
        );
        let opening = ["#[utoipa", "::path("].concat();
        let mut checked = 0;
        for (path, text) in &files {
            for chunk in text.split(&opening).skip(1) {
                let Some((described, rest)) = chunk.split_once("\n)]\n") else {
                    panic!("{path}: a description that doesn't end on a line of its own");
                };
                let signature = rest.split_once(" {\n").map_or(rest, |(s, _)| s);
                let (takes, answers) = signature.split_once(") -> ").unwrap_or((signature, ""));
                let handler = signature.lines().next().unwrap_or_default().trim();
                let at = format!("{path}: {handler}");
                let mut rest = takes;
                while let Some(query) = inside(rest, "Query<") {
                    let short = query.rsplit("::").next().unwrap_or(query);
                    assert!(
                        described.contains("params(") && described.contains(short),
                        "{at} takes Query<{query}>, and its description has no params({short})"
                    );
                    rest = &rest[rest.find("Query<").unwrap_or(0) + 6..];
                }
                if let Some(json) = inside(answers, "Json<") {
                    let body = match inside(json, "Vec<") {
                        Some(item) if json.starts_with("Vec<") => format!("[{item}]"),
                        // Any JSON at all.
                        _ if json.ends_with("serde_json::Value") => "Object".to_string(),
                        _ => json.trim_start_matches("&'static ").to_string(),
                    };
                    assert!(
                        described.contains(&format!("body = {body}")),
                        "{at} answers Json<{json}>, and its description doesn't say body = {body}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 120, "only {checked} answers were checked");
    }

    /// Two types with one name would be one schema in the document, and
    /// one of them would be wrong. `#[schema(as = OtherName)]` renames one.
    #[test]
    fn schema_names_are_not_used_twice() {
        let mut files = Vec::new();
        sources(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            &mut files,
        );
        let mut names = std::collections::BTreeMap::new();
        for (path, text) in &files {
            let mut derives = false;
            let mut renamed = None;
            for line in text.lines().map(str::trim) {
                if line.starts_with("#[derive(") {
                    derives = line.contains("ToSchema");
                    renamed = None;
                } else if let Some(name) = line.strip_prefix("#[schema(as = ") {
                    renamed = name.strip_suffix(")]");
                } else if let Some(rest) = ["pub struct ", "struct ", "pub enum ", "enum "]
                    .iter()
                    .find_map(|k| line.strip_prefix(k))
                {
                    let own = rest
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or_default();
                    if derives {
                        let name = renamed.unwrap_or(own).to_string();
                        if let Some(other) = names.insert(name.clone(), path.clone()) {
                            panic!("the schema {name} is defined in {other} and in {path}");
                        }
                    }
                    derives = false;
                    renamed = None;
                }
            }
        }
        assert!(names.len() > 150);
    }

    /// `docs/openapi.json` is what the code says. When this fails, run
    /// `cargo run -- openapi > ../docs/openapi.json` (and `npm run gen:api`
    /// in `frontend/`).
    #[test]
    fn the_committed_document_is_current() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/openapi.json");
        let committed = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            committed == pretty(),
            "docs/openapi.json is out of date: run `cargo run -- openapi > ../docs/openapi.json` \
             in backend/, then `npm run gen:api` in frontend/"
        );
    }
}
