//! The handlers that change a spool: the use of filament, a patch, and NFC
//! tags.

use super::auth::Caller;
use super::routes::{one_shaped, spool_by_number};
use super::shape::{DEFAULT_DENSITY, time};
use crate::{
    AppState,
    error::{AppError, AppResult},
    events::{Change, audience},
    logging::mask,
    models::Role,
    repo::{
        activity::{self, Action},
        spool_tags,
        spoolman::{self as store, Used},
        spools,
    },
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// A view-only account looks and changes nothing.
pub(super) fn check_write(me: &Caller) -> AppResult<()> {
    if me.user.role == Role::Viewer {
        return Err(AppError::Forbidden(
            "This account is view only, so it can't change anything.".into(),
        ));
    }
    Ok(())
}

/// A JSON object from the body, whatever its Content-Type says: not every
/// client sends one.
pub(super) fn object(body: &Bytes) -> AppResult<Map<String, Value>> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(AppError::BadRequest(
            "The request body isn't a JSON object.".into(),
        )),
    }
}

/// A number in the body, if it's there and not null.
pub(super) fn number(body: &Map<String, Value>, key: &str) -> AppResult<Option<f64>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(AppError::BadRequest(format!("{key} isn't a number."))),
    }
}

/// The most one report may say was used: 100 kg, or 100 km. Far more than
/// any spool, and small enough that working out the grams can't overflow.
pub(super) const MAX_USE_G: Decimal = Decimal::from_parts(100_000, 0, 0, false, 0);
pub(super) const MAX_USE_MM: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);

/// At most this many NFC cards on one spool, set at once.
pub(super) const MAX_CARDS: usize = 20;

/// Grams in `length_mm` of filament: its length times its cross-section,
/// times its density, as Spoolman works it out.
pub fn grams_of_length(
    length_mm: Decimal,
    diameter_mm: Decimal,
    density_g_cm3: Decimal,
) -> Option<Decimal> {
    let r = diameter_mm / Decimal::TWO;
    let mm3 = length_mm
        .checked_mul(Decimal::PI)?
        .checked_mul(r)?
        .checked_mul(r)?;
    density_g_cm3
        .checked_mul(mm3)?
        .checked_div(Decimal::ONE_THOUSAND)
}

/// `PUT /spool/{id}/use`: the filament a printer used, by weight (g) or by
/// length (mm), which comes off the spool, never below 0. Not for a spool in
/// a printer Rollcall follows: Rollcall logs that printer's prints itself,
/// so the report is left out rather than counted twice.
pub(super) async fn use_spool(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let body = object(&body)?;
    let (weight, length) = (number(&body, "use_weight")?, number(&body, "use_length")?);
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    let to_dec = |v: f64, what: &str, max: Decimal| {
        let d = Decimal::try_from(v)
            .ok()
            .filter(|d| *d >= Decimal::ZERO)
            .ok_or_else(|| AppError::BadRequest(format!("{what} must be 0 or more.")))?;
        if d > max {
            return Err(AppError::BadRequest(format!(
                "{what} can be at most {max}: that's more filament than a spool holds."
            )));
        }
        Ok(d)
    };
    tracing::debug!(
        "Spoolman API: account {} reports using {} on spool {number_text} ({})",
        me.user.id,
        match (weight, length) {
            (Some(w), _) => format!("{w} g"),
            (_, Some(l)) => format!("{l} mm"),
            _ => "nothing".into(),
        },
        spool.id
    );
    let grams = match (weight, length) {
        (Some(_), Some(_)) => {
            return Err(AppError::BadRequest(
                "Only specify either use_weight or use_length.".into(),
            ));
        }
        (None, None) => {
            return Err(AppError::BadRequest(
                "Either use_weight or use_length must be specified.".into(),
            ));
        }
        (Some(w), None) => to_dec(w, "use_weight", MAX_USE_G)?,
        (None, Some(l)) => grams_of_length(
            to_dec(l, "use_length", MAX_USE_MM)?,
            spool.diameter_mm,
            spool
                .density_g_cm3
                .filter(|d| *d > Decimal::ZERO)
                .unwrap_or(DEFAULT_DENSITY),
        )
        .ok_or_else(|| AppError::BadRequest("use_length is too large.".into()))?,
    };
    if !grams.is_zero() {
        let used = store::use_filament(&s.pool, me.user.id, spool.id, grams.round_dp(6)).await?;
        if used == Used::Started {
            let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
            activity::spool(
                &s.pool,
                Some(me.user.id),
                &after,
                Action::Weight,
                Some("a printer started using it, as it reported through the Spoolman API".into()),
            )
            .await;
            announce(&s, me.user.id).await;
        }
    }
    let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
    one_shaped(&s, &after).await
}

/// Open pages of the accounts that see the spools reload them.
pub(super) async fn announce(s: &AppState, me: Uuid) {
    match audience(&s.pool, me).await {
        Ok(users) => s.events.send(Change {
            topic: "spools".into(),
            client: None,
            users,
        }),
        Err(e) => tracing::warn!("the Spoolman API's change wasn't announced: {e}"),
    }
}

/// The UIDs in a `card_uids` value: JSON text holding a comma-separated
/// list (`"\"04A1B2,AABBCCDD\""`), or the list itself, which clients take
/// too. Each is normalized; one that isn't hex is refused.
pub fn card_uids(value: &Value) -> AppResult<Vec<String>> {
    let text = match value {
        Value::Null => String::new(),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::String(inner)) => inner,
            _ => s.clone(),
        },
        _ => {
            return Err(AppError::BadRequest(
                "extra.card_uids is text: the UIDs, separated by commas, as JSON.".into(),
            ));
        }
    };
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(',').map(str::trim).filter(|u| !u.is_empty()) {
        let uid = spool_tags::normalize(raw)
            .ok_or_else(|| AppError::BadRequest(format!("The card UID {raw} isn't in hex.")))?;
        if !out.contains(&uid) {
            out.push(uid);
        }
    }
    if out.len() > MAX_CARDS {
        return Err(AppError::BadRequest(format!(
            "A spool can have at most {MAX_CARDS} NFC cards."
        )));
    }
    Ok(out)
}

/// `PATCH /spool/{id}`: only a spool's NFC tags, in `extra`.
///
/// - `card_uids`, which the U1 firmware writes, is the whole list: it
///   becomes the spool's tags.
/// - `nfc_id`, which SpoolSense writes, is one tag: it's linked to the
///   spool and becomes the newest, which `nfc_id` shows; empty takes that
///   one off, and null changes nothing.
/// - `tag_format`, `nfc_link` and `active_toolhead`, which SpoolSense
///   writes beside it (its scanner sends back every extra it read), are
///   taken and not kept.
///
/// With both, `card_uids` comes first and `nfc_id` is then linked, in one
/// change: if either is refused, neither is saved. A tag on another of the
/// owner's spools moves here, and one on a spool the account can't change
/// is refused (403), as with `POST /api/spools/{id}/tags`. A spool has at
/// most 20 tags. Anything else is refused rather than ignored.
pub(super) async fn patch(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    tracing::trace!(
        "Spoolman API: PATCH spool {number_text}: {}",
        mask::bytes(&body)
    );
    let body = object(&body)?;
    let only = "Rollcall's Spoolman API changes only a spool's NFC tags (extra.card_uids or \
                extra.nfc_id). Change the rest in Rollcall.";
    if body.keys().any(|k| k != "extra") {
        return Err(AppError::BadRequest(only.into()));
    }
    let (uids, nfc) = match body.get("extra") {
        None | Some(Value::Null) => (None, None),
        Some(Value::Object(extra)) => {
            if extra.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "card_uids" | "nfc_id" | "tag_format" | "nfc_link" | "active_toolhead"
                )
            }) {
                return Err(AppError::BadRequest(only.into()));
            }
            let uids = extra.get("card_uids").map(card_uids).transpose()?;
            let nfc = match extra.get("nfc_id") {
                None | Some(Value::Null) => None,
                Some(v) => Some(nfc_id(v)?),
            };
            (uids, nfc)
        }
        Some(_) => {
            return Err(AppError::BadRequest("extra isn't an object.".into()));
        }
    };
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    let change = store::TagChange {
        list: uids,
        newest: nfc,
    };
    tracing::debug!(
        "Spoolman API: account {} changes spool {number_text} ({}): card_uids {:?}, nfc_id {:?}",
        me.user.id,
        spool.id,
        change.list,
        change.newest
    );
    if change.list.is_some() || change.newest.is_some() {
        store::change_tags(&s.pool, me.user.id, spool.id, &change, MAX_CARDS).await?;
        announce(&s, me.user.id).await;
    }
    let after = spools::get_spool(&s.pool, me.user.id, spool.id).await?;
    one_shaped(&s, &after).await
}

/// The UID in an `nfc_id` value, which SpoolSense writes as JSON text
/// (`"\"04A2B3C4\""`), normalized; None for an empty one (`"\"\""`). It
/// holds one tag. Text that isn't JSON is refused, as Spoolman refuses an
/// extra that isn't, rather than read as empty.
pub(super) fn nfc_id(value: &Value) -> AppResult<Option<String>> {
    let bad = || AppError::BadRequest("extra.nfc_id is one UID in hex, as JSON text.".into());
    let inner = match value {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::String(inner)) => inner,
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    let inner = inner.trim();
    if inner.is_empty() {
        return Ok(None);
    }
    if inner.contains(',') {
        return Err(AppError::BadRequest(
            "extra.nfc_id holds one UID; use card_uids for a list.".into(),
        ));
    }
    spool_tags::normalize(inner).map(Some).ok_or_else(bad)
}

/// A native tag as Spoolman shows it: its UID and when it was linked.
/// Rollcall keeps no tag format, so `format` is left out, as Spoolman
/// leaves it out when it has none.
pub(super) fn tag_json(uid: &str, added: DateTime<Utc>) -> Value {
    json!({ "uid": uid, "added": time(added) })
}

/// `POST /spool/{id}/tag` with `{"uid", "format"}`: links the tag (201
/// with it). Already on this spool, nothing changes. On another spool the
/// account can change: 409 with that spool's number, as Spoolman answers,
/// so the app can offer to move it; on one it can't change: 403.
pub(super) async fn link_tag(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Response> {
    let body = object(&body)?;
    let raw = match body.get("uid") {
        Some(Value::String(u)) => u.clone(),
        _ => {
            return Err(AppError::BadRequest(
                "uid is the tag's UID in hex, as text.".into(),
            ));
        }
    };
    let uid = spool_tags::normalize(&raw).ok_or_else(|| {
        AppError::BadRequest(format!(
            "\"{raw}\" is not a valid tag UID. A UID must be hexadecimal."
        ))
    })?;
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    if !spool.tag_uids.contains(&uid) && spool.tag_uids.len() >= MAX_CARDS {
        return Err(AppError::BadRequest(format!(
            "A spool can have at most {MAX_CARDS} NFC cards."
        )));
    }
    match spool_tags::link(&s.pool, me.user.id, spool.id, &uid, false).await {
        Ok(_) => {}
        Err(AppError::Ask {
            code: "tag_on_other_spool",
            message,
            data,
        }) => {
            let other = data["spool"]["id"]
                .as_str()
                .and_then(|i| i.parse::<Uuid>().ok());
            let number = match other {
                Some(other) => store::numbers(&s.pool, &[other], &[], &[])
                    .await?
                    .spools
                    .get(&other)
                    .copied(),
                None => None,
            };
            tracing::debug!(
                "Spoolman API: tag {uid} is on spool {number:?}, not spool {number_text}; not moved"
            );
            let body = json!({ "message": message, "spool_id": number });
            return Ok((axum::http::StatusCode::CONFLICT, Json(body)).into_response());
        }
        Err(e) => return Err(e),
    }
    tracing::debug!(
        "Spoolman API: account {} linked tag {uid} to spool {number_text} ({})",
        me.user.id,
        spool.id
    );
    announce(&s, me.user.id).await;
    let added = store::tag_times(&s.pool, &[spool.id])
        .await?
        .get(&(spool.id, uid.clone()))
        .copied()
        .unwrap_or_else(Utc::now);
    Ok((axum::http::StatusCode::CREATED, Json(tag_json(&uid, added))).into_response())
}

/// `DELETE /spool/{id}/tag/{uid}`: takes the tag off the spool (204), the
/// UID matched in any spelling. Not a UID: 400; not on the spool: 404.
pub(super) async fn unlink_tag(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    Path((_, number_text, uid)): Path<(String, String, String)>,
) -> AppResult<axum::http::StatusCode> {
    let uid = spool_tags::normalize(&uid).ok_or_else(|| {
        AppError::BadRequest(format!(
            "\"{uid}\" is not a valid tag UID. A UID must be hexadecimal."
        ))
    })?;
    let spool = spool_by_number(&s, &me, &number_text).await?;
    check_write(&me)?;
    spool_tags::unlink(&s.pool, me.user.id, spool.id, &uid).await?;
    tracing::debug!(
        "Spoolman API: account {} took tag {uid} off spool {number_text} ({})",
        me.user.id,
        spool.id
    );
    announce(&s, me.user.id).await;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn a_length_is_weighed_as_spoolman_does() {
        // Spoolman: 1000 mm of 1.75 mm filament at 1.24 g/cm³ is 2.98 g.
        let g = grams_of_length(dec!(1000), dec!(1.75), dec!(1.24)).unwrap();
        assert_eq!(g.round_dp(3), dec!(2.983));
        assert_eq!(
            grams_of_length(dec!(0), dec!(1.75), dec!(1.24)),
            Some(dec!(0))
        );
        // Too large to work out is None, not a panic.
        assert_eq!(grams_of_length(Decimal::MAX, dec!(1.75), dec!(1.24)), None);
    }

    #[test]
    fn card_uids_come_double_encoded_or_plain() {
        assert_eq!(
            card_uids(&json!("\"04a1b2c3,AA:BB:CC:DD\"")).unwrap(),
            ["04A1B2C3", "AABBCCDD"]
        );
        assert_eq!(
            card_uids(&json!("04A1B2C3, 04a1b2c3")).unwrap(),
            ["04A1B2C3"]
        );
        assert!(card_uids(&json!("\"\"")).unwrap().is_empty());
        assert!(card_uids(&Value::Null).unwrap().is_empty());
        assert!(card_uids(&json!("\"zz\"")).is_err());
        assert!(card_uids(&json!(12)).is_err());
    }
}
