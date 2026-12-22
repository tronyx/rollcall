//! The handlers for reading: status, custom fields, spools, filaments and
//! vendors, and the answer to a write that isn't allowed.

use super::VERSION;
use super::auth::Caller;
use super::shape::{FilamentFacts, filament_json, shape, vendor_json};
use super::socket::{is_upgrade, upgrade};
use crate::{
    AppState,
    error::{AppError, AppResult},
    models::{SpoolFilter, SpoolStatus, SpoolView, color_list},
    repo::{
        spool_tags,
        spoolman::{self as store, ListedFilament, Numbers},
        spools,
    },
};
use axum::{
    Extension, Json,
    extract::{FromRequestParts, Path, Request, State},
    http::HeaderValue,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::cmp::Ordering;
use uuid::Uuid;

/// Adding, changing or deleting brands, filaments and spools, which apps
/// such as SpoolPainter try: Rollcall's own pages do that.
pub(super) async fn read_only() -> AppError {
    AppError::BadRequest(
        "Rollcall's Spoolman API doesn't add, change or delete brands, filaments or spools \
         (apart from a spool's NFC tags). Do that in Rollcall."
            .into(),
    )
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

pub(super) async fn health() -> Json<Value> {
    Json(json!({ "status": "healthy" }))
}

pub(super) async fn info(State(s): State<AppState>) -> Json<Value> {
    let db_type = match s.pool.backend() {
        crate::db::Backend::Postgres => "postgres",
        crate::db::Backend::Sqlite => "sqlite",
        crate::db::Backend::MySql => "mysql",
    };
    Json(json!({
        "version": VERSION,
        "debug_mode": false,
        "automatic_backups": false,
        "data_dir": "",
        "logs_dir": "",
        "backups_dir": "",
        "db_type": db_type,
    }))
}

/// `GET /setting/{key}`: only the currency, which Fluidd shows prices in.
/// Like every Spoolman setting, the value is JSON in a string.
pub(super) async fn setting(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, key)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    if key != "currency" {
        return Err(AppError::NotFound("setting"));
    }
    let settings = crate::repo::settings::get_settings(&s.pool, me.user.id).await?;
    Ok(Json(json!({
        "value": Value::String(settings.default_currency).to_string(),
        "is_set": true,
        "type": "string",
    })))
}

// ---------------------------------------------------------------------------
// Custom fields
// ---------------------------------------------------------------------------

/// The custom fields there are: the U1 firmware's and SpoolSense's, which
/// Rollcall fills in from what it knows (a spool's NFC tags, a filament's
/// finish). SpoolSense's `tag_format`, `nfc_link` and `active_toolhead`
/// are taken and not kept; `nfc_link` reads `"user"` on a tagged spool.
pub(super) fn known_fields(entity: &str) -> Option<Vec<Value>> {
    let field = |key: &str, name: &str| {
        json!({
            "key": key,
            "entity_type": entity,
            "name": name,
            "order": 1,
            "field_type": "text",
            "default_value": "\"\"",
        })
    };
    match entity {
        "spool" => Some(vec![
            field("card_uids", "Card UIDs"),
            field("nfc_id", "nfc_id"),
            field("tag_format", "tag_format"),
            field("nfc_link", "nfc_link"),
            field("active_toolhead", "active_toolhead"),
        ]),
        "filament" => Some(vec![field("variant", "Variant")]),
        "vendor" => Some(Vec::new()),
        _ => None,
    }
}

pub(super) async fn fields(
    Path((_, entity)): Path<(String, String)>,
) -> AppResult<Json<Vec<Value>>> {
    known_fields(&entity)
        .map(Json)
        .ok_or(AppError::NotFound("entity type"))
}

/// `POST /field/{entity}/{key}`: a field that is already there (the U1
/// firmware and SpoolSense add their fields when they're missing) is left
/// as it is. Others can't be added.
pub(super) async fn add_field(
    Path((_, entity, key)): Path<(String, String, String)>,
) -> AppResult<Json<Vec<Value>>> {
    let list = known_fields(&entity).ok_or(AppError::NotFound("entity type"))?;
    if list.iter().any(|f| f["key"] == key.as_str()) {
        return Ok(Json(list));
    }
    Err(AppError::BadRequest(format!(
        "Rollcall can't add the custom field {key}: its Spoolman API has only card_uids, \
         nfc_id, tag_format, nfc_link and active_toolhead on spools and variant on filaments."
    )))
}

// ---------------------------------------------------------------------------
// Spools
// ---------------------------------------------------------------------------

/// What `GET /spool` takes.
#[derive(Debug, Default, PartialEq)]
pub(super) struct ListQuery {
    pub(super) limit: Option<usize>,
    pub(super) offset: usize,
    pub(super) sort: Vec<(Vec<String>, bool)>,
    pub(super) allow_archived: bool,
    pub(super) tag: Option<String>,
}

/// The fields of a spool, for `sort`.
pub(super) const SPOOL_FIELDS: &[&str] = &[
    "id",
    "registered",
    "first_used",
    "last_used",
    "filament",
    "price",
    "remaining_weight",
    "initial_weight",
    "spool_weight",
    "used_weight",
    "remaining_length",
    "used_length",
    "location",
    "lot_nr",
    "comment",
    "archived",
    "extra",
];

/// A yes or no in a query, as Spoolman (FastAPI) reads one.
pub(super) fn yes_no(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Reads the query of `GET /spool`. Spoolman's other filters aren't here,
/// and are refused rather than ignored (as Spoolman ignores unknown ones),
/// so no client takes a list for filtered when it isn't.
pub(super) fn list_query(raw: Option<&str>) -> AppResult<ListQuery> {
    let mut out = ListQuery::default();
    for (k, v) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        let bad = |what: &str| AppError::BadRequest(format!("{k}={v}: {what}"));
        match k.as_ref() {
            "limit" => out.limit = Some(v.parse().map_err(|_| bad("not a whole number"))?),
            "offset" => out.offset = v.parse().map_err(|_| bad("not a whole number"))?,
            "allow_archived" => {
                out.allow_archived = yes_no(&v).ok_or_else(|| bad("not true or false"))?
            }
            // Not one of Spoolman's filters (it ignores what it doesn't
            // know), but the SpoolSense scanner sends archived=false: read
            // as allow_archived, so false is the default list.
            "archived" => {
                out.allow_archived = yes_no(&v).ok_or_else(|| bad("not true or false"))?
            }
            "tag" => {
                out.tag = Some(spool_tags::normalize(&v).ok_or_else(|| bad("not a UID in hex"))?)
            }
            "sort" => {
                for item in v.split(',').map(str::trim).filter(|i| !i.is_empty()) {
                    let (field, dir) = item.split_once(':').unwrap_or((item, "asc"));
                    let path: Vec<String> = field.split('.').map(str::to_string).collect();
                    if !SPOOL_FIELDS.contains(&path[0].as_str()) {
                        return Err(bad(&format!("can't sort by {field}")));
                    }
                    let asc = match dir.to_ascii_lowercase().as_str() {
                        "asc" => true,
                        "desc" => false,
                        _ => return Err(bad("sort by field:asc or field:desc")),
                    };
                    out.sort.push((path, asc));
                }
            }
            other => {
                return Err(AppError::BadRequest(format!(
                    "Rollcall's Spoolman API doesn't filter spools by {other}. It takes \
                     limit, offset, sort, allow_archived, archived and tag."
                )));
            }
        }
    }
    Ok(out)
}

/// What sits at a dotted path in a spool's JSON.
pub(super) fn at<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, key| v.get(key))
}

/// Two values of one field, in order: numbers by size, text without case,
/// and a missing value last.
pub(super) fn compare(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    let a = a.filter(|v| !v.is_null());
    let b = b.filter(|v| !v.is_null());
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x
            .as_f64()
            .partial_cmp(&y.as_f64())
            .unwrap_or(Ordering::Equal),
        (Some(Value::String(x)), Some(Value::String(y))) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// Puts the spools in the order `sort` asks for, then by id.
pub(super) fn sort_spools(spools: &mut [Value], sort: &[(Vec<String>, bool)]) {
    spools.sort_by(|a, b| {
        for (path, asc) in sort {
            let o = compare(at(a, path), at(b, path));
            let o = if *asc { o } else { o.reverse() };
            if o != Ordering::Equal {
                return o;
            }
        }
        a["id"].as_i64().cmp(&b["id"].as_i64())
    });
}

/// A spool Spoolman would call archived: one used up or archived in
/// Rollcall, which a printer's list leaves out unless asked.
pub(super) fn archived(s: &SpoolView) -> bool {
    matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived)
}

/// `GET /spool`: the spools the account can see, or, asked to upgrade, the
/// WebSocket Moonraker listens on.
pub(super) async fn list(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    if is_upgrade(&req) {
        return Ok(upgrade(s, me, req).await);
    }
    let query = list_query(req.uri().query())?;
    // Used-up and archived spools are left out by the query itself unless
    // asked for: on a long-running install they are most of the list.
    let filter = SpoolFilter {
        include_empty: query.allow_archived,
        ..SpoolFilter::default()
    };
    let mut found: Vec<SpoolView> = spools::list_spools(&s.pool, me.user.id, &filter)
        .await?
        .into_iter()
        .filter(|sp| query.allow_archived || !archived(sp))
        .filter(|sp| query.tag.as_ref().is_none_or(|t| sp.tag_uids.contains(t)))
        .collect();
    let total = found.len();
    let (offset, limit) = (query.offset, query.limit.unwrap_or(usize::MAX));
    let by_number = query
        .sort
        .iter()
        .all(|(path, _)| path.len() == 1 && path[0] == "id");
    let page: Vec<Value> = if by_number {
        // In Spoolman's own order, by number: only the page is shaped.
        let ids: Vec<Uuid> = found.iter().map(|sp| sp.id).collect();
        let numbers = store::numbers(&s.pool, &ids, &[], &[]).await?;
        found.sort_by_key(|sp| numbers.spools.get(&sp.id).copied());
        if query.sort.first().is_some_and(|(_, asc)| !asc) {
            found.reverse();
        }
        let page: Vec<SpoolView> = found.into_iter().skip(offset).take(limit).collect();
        shape(&s, &page).await?
    } else {
        let mut shaped = shape(&s, &found).await?;
        sort_spools(&mut shaped, &query.sort);
        shaped.into_iter().skip(offset).take(limit).collect()
    };
    let mut res = Json(page).into_response();
    res.headers_mut()
        .insert("x-total-count", HeaderValue::from(total));
    Ok(res)
}

/// The spool a number in the address stands for, as `me` sees it.
pub(super) async fn spool_by_number(
    s: &AppState,
    me: &Caller,
    number: &str,
) -> AppResult<SpoolView> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("spool"))?;
    let id = store::spool_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    spools::get_spool(&s.pool, me.user.id, id).await
}

pub(super) async fn one_shaped(s: &AppState, spool: &SpoolView) -> AppResult<Json<Value>> {
    shape(s, std::slice::from_ref(spool))
        .await?
        .pop()
        .map(Json)
        .ok_or(AppError::NotFound("spool"))
}

/// `GET /spool/{id}`. Asked to upgrade, the WebSocket, as on `/spool`.
pub(super) async fn one(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    let (mut parts, body) = req.into_parts();
    let Path((_, number)) = Path::<(String, String)>::from_request_parts(&mut parts, &s)
        .await
        .map_err(|_| AppError::NotFound("spool"))?;
    let spool = spool_by_number(&s, &me, &number).await?;
    let req = Request::from_parts(parts, body);
    if is_upgrade(&req) {
        return Ok(upgrade(s, me, req).await);
    }
    Ok(one_shaped(&s, &spool).await?.into_response())
}

// ---------------------------------------------------------------------------
// Filaments and vendors (brands)
// ---------------------------------------------------------------------------

/// The filaments the caller sees (only `only`, when given) and their
/// numbers, numbering what has none yet.
pub(super) async fn listed(
    s: &AppState,
    me: &Caller,
    only: Option<Uuid>,
) -> AppResult<(Vec<ListedFilament>, Numbers)> {
    let list = store::listed_filaments(&s.pool, me.user.id, only).await?;
    let ids: Vec<Uuid> = list.iter().map(|f| f.id).collect();
    let brands: Vec<Uuid> = list.iter().map(|f| f.brand_id).collect();
    let numbers = store::numbers(&s.pool, &[], &ids, &brands).await?;
    Ok((list, numbers))
}

pub(super) fn colors_of(f: &ListedFilament) -> Vec<String> {
    color_list(
        f.color_hex.as_ref(),
        f.color_hex_secondary.as_ref(),
        &f.extra_color_hexes,
    )
}

/// The filaments in Spoolman's shape, by number.
pub(super) fn shaped_filaments(list: &[ListedFilament], n: &Numbers) -> Vec<Value> {
    let mut out: Vec<(i64, Value)> = list
        .iter()
        .filter_map(|f| {
            let number = *n.filaments.get(&f.id)?;
            let colors = colors_of(f);
            Some((number, filament_json(&FilamentFacts::listed(f, &colors), n)))
        })
        .collect();
    out.sort_by_key(|(number, _)| *number);
    out.into_iter().map(|(_, v)| v).collect()
}

/// The brands of those filaments, once each, by number.
pub(super) fn shaped_vendors(list: &[ListedFilament], n: &Numbers) -> Vec<(i64, Value)> {
    let mut out: Vec<(i64, Value)> = Vec::new();
    for f in list {
        let Some(&number) = n.vendors.get(&f.brand_id) else {
            continue;
        };
        if out.iter().any(|(seen, _)| *seen == number) {
            continue;
        }
        out.push((number, vendor_json(&FilamentFacts::listed(f, &[]), n)));
    }
    out.sort_by_key(|(number, _)| *number);
    out
}

/// `GET /filament`: your filaments and those of the spools shared with you.
pub(super) async fn filaments(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
) -> AppResult<Json<Vec<Value>>> {
    let (list, n) = listed(&s, &me, None).await?;
    Ok(Json(shaped_filaments(&list, &n)))
}

/// `GET /filament/{id}`.
pub(super) async fn filament(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("filament"))?;
    let id = store::filament_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("filament"))?;
    let (list, n) = listed(&s, &me, Some(id)).await?;
    shaped_filaments(&list, &n)
        .pop()
        .map(Json)
        .ok_or(AppError::NotFound("filament"))
}

/// `GET /vendor`: the brands of the filaments you see.
pub(super) async fn vendors(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
) -> AppResult<Json<Vec<Value>>> {
    let (list, n) = listed(&s, &me, None).await?;
    Ok(Json(
        shaped_vendors(&list, &n)
            .into_iter()
            .map(|(_, v)| v)
            .collect(),
    ))
}

/// `GET /vendor/{id}`: a brand of a filament you see.
pub(super) async fn vendor(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let number: i64 = number.parse().map_err(|_| AppError::NotFound("vendor"))?;
    store::brand_by_number(&s.pool, number)
        .await?
        .ok_or(AppError::NotFound("vendor"))?;
    let (list, n) = listed(&s, &me, None).await?;
    shaped_vendors(&list, &n)
        .into_iter()
        .find(|(seen, _)| *seen == number)
        .map(|(_, v)| Json(v))
        .ok_or(AppError::NotFound("vendor"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_takes_what_spoolman_clients_send() {
        assert_eq!(list_query(None).unwrap(), ListQuery::default());
        let q = list_query(Some(
            "limit=1000&offset=5&allow_archived=true&tag=04:a1&sort=filament.vendor.name:desc,id",
        ))
        .unwrap();
        assert_eq!(q.limit, Some(1000));
        assert_eq!(q.offset, 5);
        assert!(q.allow_archived);
        assert_eq!(q.tag.as_deref(), Some("04A1"));
        assert_eq!(
            q.sort,
            [
                (
                    vec!["filament".into(), "vendor".into(), "name".into()],
                    false
                ),
                (vec!["id".into()], true)
            ]
        );
        for bad in [
            "limit=x",
            "allow_archived=maybe",
            "tag=zz",
            "sort=nope",
            "sort=id:up",
            "location=Shelf",
        ] {
            assert!(list_query(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn sorting_puts_missing_values_last() {
        let mut v = vec![
            json!({"id": 1, "location": "b"}),
            json!({"id": 2}),
            json!({"id": 3, "location": "A"}),
        ];
        sort_spools(&mut v, &[(vec!["location".into()], true)]);
        let ids: Vec<i64> = v.iter().map(|x| x["id"].as_i64().unwrap()).collect();
        assert_eq!(ids, [3, 1, 2]);
    }
}
