//! Readings that arrive over MQTT (`repo::mqtt_inputs`): a hygrometer's
//! humidity for a spool or a location, or a scale's weight for a spool.
//! They go the way the same reading would through the API.

use crate::{
    db::Db,
    models::NewHumidityReading,
    repo::{
        humidity,
        mqtt_inputs::{self, MqttInput},
        scale,
    },
};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{collections::HashMap, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

/// A humidity sensor reports every few minutes or seconds; a reading is
/// kept when it differs from the last one kept by this much, or after
/// `KEEP_EVERY` without one.
const WORTH_KEEPING: Decimal = Decimal::ONE;
const KEEP_EVERY: Duration = Duration::from_secs(30 * 60);

/// What a message holds.
#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    /// The humidity in percent, or the weight in grams.
    pub value: Option<Decimal>,
    pub temperature_c: Option<Decimal>,
    /// A scale's message may name the spool, as its tag does.
    pub spool: Option<String>,
    pub tag_uid: Option<String>,
}

fn number(v: &Value) -> Option<Decimal> {
    match v {
        Value::Number(n) => n
            .to_string()
            .parse()
            .ok()
            .or_else(|| n.as_f64().and_then(|f| Decimal::try_from(f).ok())),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn first(v: &Value, names: &[&str]) -> Option<Decimal> {
    names.iter().find_map(|n| v.get(n).and_then(number))
}

fn text(v: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| match v.get(n) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    })
}

/// Reads a message: a bare number, or JSON with the number under one of
/// the names sensors use (Zigbee2MQTT, ESPHome and Tasmota among them).
pub fn parse(kind: &str, payload: &[u8]) -> Reading {
    let Ok(raw) = std::str::from_utf8(payload) else {
        return Reading::default();
    };
    let raw = raw.trim();
    if let Ok(n) = raw.parse::<Decimal>() {
        return Reading {
            value: Some(n),
            ..Default::default()
        };
    }
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Reading::default();
    };
    if !v.is_object() {
        return Reading {
            value: number(&v),
            ..Default::default()
        };
    }
    let value = if kind == "scale" {
        first(&v, &["weight_g", "weight", "grams", "value"])
    } else {
        first(
            &v,
            &[
                "humidity",
                "humidity_pct",
                "relative_humidity",
                "rh",
                "value",
            ],
        )
    };
    Reading {
        value,
        temperature_c: first(&v, &["temperature", "temperature_c", "temp"]),
        spool: text(&v, &["spool"]),
        tag_uid: text(&v, &["tag_uid", "uid"]),
    }
}

/// The last humidity kept for each topic, so a chatty sensor doesn't fill
/// the history.
#[derive(Default)]
pub struct Kept(HashMap<Uuid, (Instant, Decimal)>);

impl Kept {
    fn skip(&self, input: Uuid, pct: Decimal) -> bool {
        self.0.get(&input).is_some_and(|(at, last)| {
            at.elapsed() < KEEP_EVERY && (pct - *last).abs() < WORTH_KEEPING
        })
    }
}

/// Uses a message for the topic it came on. Returns what came of it, in
/// words, and the account whose pages should reload when something changed.
pub async fn take(
    pool: &Db,
    kept: &mut Kept,
    input: &MqttInput,
    payload: &[u8],
) -> (String, Option<Uuid>) {
    let reading = parse(&input.kind, payload);
    let Some(value) = reading.value else {
        return ("No number in that message.".into(), None);
    };
    let outcome = if input.kind == "scale" {
        weigh(pool, input, value, reading).await
    } else {
        humid(pool, kept, input, value, reading.temperature_c).await
    };
    match outcome {
        Ok((said, changed)) => (said, changed.then_some(input.owner_id)),
        Err(e) => (e, None),
    }
}

async fn humid(
    pool: &Db,
    kept: &mut Kept,
    input: &MqttInput,
    pct: Decimal,
    temperature_c: Option<Decimal>,
) -> Result<(String, bool), String> {
    let pct = pct.round_dp(1);
    if pct < Decimal::ZERO || pct > Decimal::ONE_HUNDRED {
        return Err(format!("{pct} isn't a humidity in percent."));
    }
    let said = format!("{}%", pct.normalize());
    if kept.skip(input.id, pct) {
        return Ok((said, false));
    }
    let temperature_c = temperature_c
        .map(|t| t.round_dp(1))
        .filter(|t| *t >= Decimal::from(-40) && *t <= Decimal::from(150));
    let spools = match (input.spool_id, input.location_id) {
        (Some(spool), _) => vec![spool],
        (None, Some(location)) => mqtt_inputs::spools_in(pool, input.owner_id, location)
            .await
            .map_err(|e| e.to_string())?,
        (None, None) => Vec::new(),
    };
    if spools.is_empty() {
        return Ok((format!("{said}, with no spool there to note it for"), false));
    }
    for spool in spools {
        humidity::add(
            pool,
            input.owner_id,
            spool,
            NewHumidityReading {
                measured_at: None,
                humidity_pct: pct,
                temperature_c,
                note: Some("From MQTT".into()),
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    }
    kept.0.insert(input.id, (Instant::now(), pct));
    Ok((said, true))
}

async fn weigh(
    pool: &Db,
    input: &MqttInput,
    grams: Decimal,
    reading: Reading,
) -> Result<(String, bool), String> {
    // An empty scale reports nothing worth reading.
    if grams <= Decimal::ZERO {
        return Ok(("Nothing on the scale.".into(), false));
    }
    let result = scale::weigh(
        pool,
        input.owner_id,
        scale::ScaleReading {
            weight_g: grams,
            spool: input.spool_id.map(|s| s.to_string()).or(reading.spool),
            tag_uid: reading.tag_uid,
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok((
        format!("{} g on the scale", grams.normalize()),
        result.changed,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn messages_are_read() {
        assert_eq!(parse("humidity", b" 43.5 ").value, Some(dec!(43.5)));
        assert_eq!(parse("humidity", b"\"41\"").value, Some(dec!(41)));
        // Zigbee2MQTT.
        let z = parse(
            "humidity",
            br#"{"battery":97,"humidity":38.21,"temperature":22.4,"linkquality":120}"#,
        );
        assert_eq!(z.value, Some(dec!(38.21)));
        assert_eq!(z.temperature_c, Some(dec!(22.4)));
        // A scale that read the spool's tag.
        let s = parse(
            "scale",
            br#"{"weight":812.4,"tag_uid":"04:a2:3b","spool":"A-12"}"#,
        );
        assert_eq!(s.value, Some(dec!(812.4)));
        assert_eq!(s.tag_uid.as_deref(), Some("04:a2:3b"));
        assert_eq!(s.spool.as_deref(), Some("A-12"));
        assert_eq!(parse("scale", b"1e3").value, Some(dec!(1000)));
        assert_eq!(parse("humidity", b"online"), Reading::default());
        assert_eq!(parse("humidity", &[0xff, 0xfe]), Reading::default());
        assert_eq!(parse("humidity", br#"{"state":"ON"}"#).value, None);
    }

    #[tokio::test]
    async fn a_chatty_sensor_is_kept_now_and_then() {
        let id = Uuid::new_v4();
        let mut kept = Kept::default();
        assert!(!kept.skip(id, dec!(40)));
        kept.0.insert(id, (Instant::now(), dec!(40)));
        assert!(kept.skip(id, dec!(40.4)));
        assert!(!kept.skip(id, dec!(41)));
        assert!(!kept.skip(Uuid::new_v4(), dec!(40)));
    }
}
