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
token (made under Settings › API tokens) sent as `Authorization: Bearer <token>`. \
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
    ] {
        schemas.insert(
            name.into(),
            serde_json::to_value(schema).expect("a schema is JSON"),
        );
    }
    answers_always_carry_their_fields(&paths, &mut schemas);

    let tags: BTreeSet<&str> = paths
        .values()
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
            "license": { "name": "MIT", "identifier": "MIT" },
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
                    "description": "The cookie signing in sets. The account's role decides \
                                    what it may do: a viewer `read`, a member `write`, an \
                                    admin `admin`.",
                },
                TOKEN: {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "An API token from Settings › API tokens. Its scope \
                                    decides what it may do, within its account's role: \
                                    `read` reads, `write` also changes things, and `full` \
                                    on an admin's account also does what is marked `admin`.",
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
        op.insert("security".into(), json!([]));
    } else if !op.contains_key("security") {
        let needs = if method == "get" { READ } else { WRITE };
        op.insert(
            "security".into(),
            json!([{ SESSION: [needs] }, { TOKEN: [needs] }]),
        );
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

/// Whether a property's schema allows `null`.
fn nullable(schema: &Value) -> bool {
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
        let Some(schema) = schemas.get_mut(name).and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(props) = schema.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let mut required: BTreeSet<String> = schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        required.extend(
            props
                .iter()
                .filter(|(_, p)| nullable(p))
                .map(|(k, _)| k.clone()),
        );
        // In the order the properties are listed.
        let required: Vec<&String> = props.keys().filter(|k| required.contains(*k)).collect();
        if !required.is_empty() {
            schema.insert("required".into(), json!(required));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
