//! How a value goes into a backup's JSON and comes back out, for each kind
//! of column.

use crate::db::{Arg, Kind};
use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use std::str::FromStr;
use uuid::Uuid;

pub(super) fn to_json(a: Arg) -> Value {
    match a {
        Arg::Uuid(v) => v.map_or(Value::Null, |v| v.to_string().into()),
        Arg::Text(v) => v.map_or(Value::Null, Value::from),
        Arg::Bool(v) => v.map_or(Value::Null, Value::from),
        Arg::I16(v) => v.map_or(Value::Null, Value::from),
        Arg::I32(v) => v.map_or(Value::Null, Value::from),
        Arg::I64(v) => v.map_or(Value::Null, Value::from),
        // As text, so no digits are lost.
        Arg::Dec(v) => v.map_or(Value::Null, |v| v.normalize().to_string().into()),
        Arg::Time(v) => v.map_or(Value::Null, |v| v.to_rfc3339().into()),
        Arg::Date(v) => v.map_or(Value::Null, |v| v.to_string().into()),
        Arg::Json(v) => v.unwrap_or(Value::Null),
        Arg::Bytes(v) => v.map_or(Value::Null, |v| hex(&v).into()),
    }
}

pub(super) fn from_json(kind: Kind, v: &Value) -> Result<Arg> {
    let null = v.is_null();
    let text = || {
        v.as_str()
            .ok_or_else(|| anyhow!("expected text, found {v}"))
    };
    let int = || {
        v.as_i64()
            .ok_or_else(|| anyhow!("expected a whole number, found {v}"))
    };
    Ok(match kind {
        Kind::Uuid => Arg::Uuid(if null {
            None
        } else {
            Some(Uuid::parse_str(text()?)?)
        }),
        Kind::Text => Arg::Text(if null {
            None
        } else {
            Some(text()?.to_string())
        }),
        Kind::Bool => Arg::Bool(if null {
            None
        } else {
            Some(
                v.as_bool()
                    .ok_or_else(|| anyhow!("expected true or false, found {v}"))?,
            )
        }),
        Kind::I16 => Arg::I16(if null {
            None
        } else {
            Some(i16::try_from(int()?)?)
        }),
        Kind::I32 => Arg::I32(if null {
            None
        } else {
            Some(i32::try_from(int()?)?)
        }),
        Kind::I64 => Arg::I64(if null { None } else { Some(int()?) }),
        Kind::Dec => Arg::Dec(if null {
            None
        } else if let Some(s) = v.as_str() {
            Some(Decimal::from_str(s)?)
        } else {
            Some(Decimal::from_str(&v.to_string())?)
        }),
        Kind::Time => Arg::Time(if null {
            None
        } else {
            Some(DateTime::parse_from_rfc3339(text()?)?.with_timezone(&Utc))
        }),
        Kind::Date => Arg::Date(if null {
            None
        } else {
            Some(NaiveDate::from_str(text()?)?)
        }),
        Kind::Json => Arg::Json(if null { None } else { Some(v.clone()) }),
        Kind::Bytes => Arg::Bytes(if null { None } else { Some(unhex(text()?)?) }),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        bail!("not hex: {s}");
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(Into::into))
        .collect()
}
