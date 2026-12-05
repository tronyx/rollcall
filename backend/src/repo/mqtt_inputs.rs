//! Sensors read over the MQTT broker: a topic whose messages become
//! humidity readings (for a spool, or every open spool in a location) or a
//! scale's weight for a spool.

use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The most topics one account listens to.
const MOST: i64 = 50;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct MqttInput {
    pub id: Uuid,
    #[serde(skip)]
    pub owner_id: Uuid,
    pub topic: String,
    /// `humidity` or `scale`.
    pub kind: String,
    pub spool_id: Option<Uuid>,
    pub location_id: Option<Uuid>,
    /// The spool or location, in words.
    pub target: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// What came of the last message: the reading, or why it wasn't used.
    pub last_result: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `POST /api/mqtt-inputs`.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveMqttInput {
    pub topic: String,
    pub kind: String,
    /// The spool: its id or label code.
    pub spool: Option<String>,
    pub location_id: Option<Uuid>,
}

const SELECT: &str = r#"
    SELECT i.id, i.owner_id, i.topic, i.kind, i.spool_id, i.location_id,
           coalesce(l.name, s.label_code, f.color_name) AS target,
           i.last_seen_at, i.last_result, i.created_at
    FROM mqtt_inputs i
    LEFT JOIN locations l ON l.id = i.location_id
    LEFT JOIN spools s ON s.id = i.spool_id
    LEFT JOIN filaments f ON f.id = s.filament_id
"#;

pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<MqttInput>> {
    Ok(pool
        .all(
            q(format!(
                "{SELECT} WHERE i.owner_id = $1 ORDER BY i.created_at, i.id"
            ))
            .bind(me),
        )
        .await?)
}

/// Everyone's, for subscribing.
pub async fn all(pool: &Db) -> AppResult<Vec<MqttInput>> {
    Ok(pool
        .all(q(format!("{SELECT} ORDER BY i.created_at, i.id")))
        .await?)
}

/// A topic to subscribe to exactly: no wildcards, nothing of the broker's own.
pub fn topic_ok(topic: &str) -> bool {
    !topic.is_empty()
        && topic.len() <= 500
        && !topic.starts_with('$')
        && !topic.contains(['#', '+', '\0'])
        && !topic.chars().any(char::is_control)
}

pub async fn create(pool: &Db, me: Uuid, input: SaveMqttInput) -> AppResult<MqttInput> {
    let topic = input.topic.trim().to_string();
    if !topic_ok(&topic) {
        return Err(AppError::BadRequest(
            "give the exact topic the sensor publishes to, like zigbee2mqtt/drybox, without # or +"
                .into(),
        ));
    }
    let kind = input.kind.trim().to_ascii_lowercase();
    let spool = input
        .spool
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let spool_id = match spool {
        Some(raw) => {
            let id = super::scale::resolve(pool, me, raw).await?;
            super::spools::require_edit(pool, me, id).await?;
            Some(id)
        }
        None => None,
    };
    if let Some(location) = input.location_id {
        let mine: Option<Uuid> = pool
            .scalar_opt(
                q("SELECT id FROM locations WHERE id = $1 AND owner_id = $2")
                    .bind(location)
                    .bind(me),
            )
            .await?;
        if mine.is_none() {
            return Err(AppError::NotFound("location"));
        }
    }
    match (kind.as_str(), spool_id, input.location_id) {
        ("humidity", Some(_), None) | ("humidity", None, Some(_)) => {}
        ("humidity", ..) => {
            return Err(AppError::BadRequest(
                "pick the spool or the location the sensor sits with, one of the two".into(),
            ));
        }
        ("scale", _, None) => {}
        ("scale", ..) => {
            return Err(AppError::BadRequest(
                "a scale weighs a spool, not a location".into(),
            ));
        }
        _ => {
            return Err(AppError::BadRequest("pick humidity or scale".into()));
        }
    }
    let count: i64 = pool
        .scalar(q("SELECT count(*) FROM mqtt_inputs WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MOST {
        return Err(AppError::Conflict(format!(
            "an account listens to at most {MOST} topics"
        )));
    }
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO mqtt_inputs (id, owner_id, topic, kind, spool_id, location_id, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#)
        .bind(id)
        .bind(me)
        .bind(topic)
        .bind(kind)
        .bind(spool_id)
        .bind(input.location_id)
        .bind(now()),
    )
    .await?;
    Ok(pool
        .one(q(format!("{SELECT} WHERE i.id = $1")).bind(id))
        .await?)
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM mqtt_inputs WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("MQTT topic"));
    }
    Ok(())
}

/// Notes that a message came and what was done with it.
pub async fn heard(pool: &Db, id: Uuid, result: &str) -> AppResult<()> {
    let result: String = result.chars().take(300).collect();
    pool.run(
        q("UPDATE mqtt_inputs SET last_seen_at = $1, last_result = $2 WHERE id = $3")
            .bind(now())
            .bind(result)
            .bind(id),
    )
    .await?;
    Ok(())
}

/// The owner's spools in a location that a reading there is about: the
/// ones not used up or put away.
pub async fn spools_in(pool: &Db, owner: Uuid, location: Uuid) -> AppResult<Vec<Uuid>> {
    Ok(pool
        .column(
            q(
                "SELECT id FROM spools WHERE owner_id = $1 AND location_id = $2 \
               AND status NOT IN ('empty', 'archived') ORDER BY id",
            )
            .bind(owner)
            .bind(location),
        )
        .await?)
}
