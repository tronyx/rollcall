//! Backups: every table and every photo in one zip file, which any of the
//! three databases can restore. That also makes a backup the way to move
//! Rollcall from one database to another.
//!
//! The zip holds `rollcall.json` (the rows, as JSON), `photos/<file>`, and
//! `models/<file>` for uploaded model files and thumbnails. Files a library
//! scan found stay in the library folder and aren't copied.
//! Backups are written to `BACKUP_DIR`, on a schedule the admin sets, and
//! made or restored from Settings or with `rollcall backup` and
//! `rollcall restore FILE`.

use crate::{
    db::{Arg, Backend, Db, Kind, Tx, now, q},
    error::{AppError, AppResult},
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};
use tokio::sync::Mutex;
use uuid::Uuid;

/// One backup or restore at a time.
static BUSY: Mutex<()> = Mutex::const_new(());

const FORMAT: &str = "rollcall-backup";
const VERSION: u32 = 1;
const DATA_FILE: &str = "rollcall.json";

pub struct Table {
    pub name: &'static str,
    pub columns: &'static [(&'static str, Kind)],
}

/// What the schema has that a backup leaves out on purpose, as `(table,
/// column)`, with `*` for a whole table. A test compares this and
/// [`TABLES`] with the live schema on every database, so a table or column
/// a migration adds must go in one or the other.
pub const NOT_BACKED_UP: &[(&str, &str)] = &[
    // Sign-ins: everyone signs in again after a restore.
    ("sessions", "*"),
    // The migrations' own record; a restore goes into a migrated database.
    ("_sqlx_migrations", "*"),
    // Links a slicer fetches a model file from, good for a few minutes.
    ("model_file_links", "*"),
    // The one row's key: a restore updates the row that is there.
    ("app_settings", "id"),
    // When this server last made a backup, which the backup can't say.
    ("app_settings", "last_backup_at"),
    ("app_settings", "last_backup_error"),
    ("app_settings", "last_backup_error_at"),
    // What the background jobs were doing.
    ("jobs", "*"),
    // When an MQTT topic was last heard, and what it said.
    ("mqtt_inputs", "last_seen_at"),
    ("mqtt_inputs", "last_result"),
    // Saved secrets aren't in a backup's tables. With `SECRET_KEY` set they
    // travel encrypted, in the backup's `secrets`; without it they stay out
    // and are entered again after a restore into another database.
    ("app_settings", "ai_api_key"),
    ("app_settings", "smtp_password"),
    ("app_settings", "mqtt_password"),
    ("notification_channels", "token"),
    ("printer_connections", "secret"),
    // How a channel's last message went.
    ("notification_channels", "last_sent_at"),
    ("notification_channels", "last_error"),
    // The print a printer is on right now, and whether it was logged.
    ("printer_connections", "job_key"),
    ("printer_connections", "job_logged"),
    ("printer_connections", "job_started_at"),
    ("printer_connections", "job_trays"),
];

/// The tables a backup holds, parents before children. Sessions are left
/// out, so everyone signs in again after a restore. `app_settings` has one
/// row, which a restore updates.
pub const TABLES: &[Table] = &[
    Table {
        name: "users",
        columns: &[
            ("id", Kind::Uuid),
            ("username", Kind::Text),
            ("password_hash", Kind::Text),
            ("is_admin", Kind::Bool),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("role", Kind::Text),
        ],
    },
    Table {
        name: "api_tokens",
        columns: &[
            ("id", Kind::Uuid),
            ("user_id", Kind::Uuid),
            ("name", Kind::Text),
            ("token_hash", Kind::Bytes),
            ("created_at", Kind::Time),
            ("last_used_at", Kind::Time),
            ("scope", Kind::Text),
            ("expires_at", Kind::Time),
        ],
    },
    Table {
        name: "brands",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("website", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "materials",
        columns: &[
            ("id", Kind::Uuid),
            ("code", Kind::Text),
            ("display_name", Kind::Text),
            ("family", Kind::Text),
            ("density_g_cm3", Kind::Dec),
            ("default_drying_temp_c", Kind::I16),
            ("default_drying_time_min", Kind::I32),
            ("is_abrasive", Kind::Bool),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("default_nozzle_temp_min_c", Kind::I16),
            ("default_nozzle_temp_max_c", Kind::I16),
            ("default_bed_temp_min_c", Kind::I16),
            ("default_bed_temp_max_c", Kind::I16),
            ("dry_after_days", Kind::I32),
        ],
    },
    Table {
        name: "reusable_spools",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("weight_g", Kind::Dec),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "app_settings",
        columns: &[
            ("low_stock_threshold_g", Kind::Dec),
            ("default_currency", Kind::Text),
            ("updated_at", Kind::Time),
            ("registration_enabled", Kind::Bool),
            ("local_network_for_all", Kind::Bool),
            ("storage_quota_mb", Kind::I32),
            ("backup_enabled", Kind::Bool),
            ("backup_interval_hours", Kind::I32),
            ("backup_keep", Kind::I32),
            // The AI step, but not its API key, which stays out of backups.
            ("ai_provider", Kind::Text),
            ("ai_url", Kind::Text),
            ("ai_model", Kind::Text),
            // The mail server and MQTT broker, but not their passwords.
            ("smtp_host", Kind::Text),
            ("smtp_port", Kind::I32),
            ("smtp_security", Kind::Text),
            ("smtp_username", Kind::Text),
            ("smtp_from", Kind::Text),
            ("mqtt_tls", Kind::Text),
            ("mqtt_ca", Kind::Text),
            ("mqtt_enabled", Kind::Bool),
            ("mqtt_host", Kind::Text),
            ("mqtt_port", Kind::I32),
            ("mqtt_username", Kind::Text),
            ("mqtt_prefix", Kind::Text),
        ],
    },
    Table {
        name: "user_settings",
        columns: &[
            ("user_id", Kind::Uuid),
            ("low_stock_threshold_g", Kind::Dec),
            ("default_currency", Kind::Text),
            ("updated_at", Kind::Time),
            ("mcp_write", Kind::Bool),
            ("electricity_rate", Kind::Dec),
            ("humidity_alert_pct", Kind::Dec),
            ("quick_deduct_1_g", Kind::Dec),
            ("quick_deduct_2_g", Kind::Dec),
            ("reorder_days_ahead", Kind::I32),
        ],
    },
    Table {
        name: "locations",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("kind", Kind::Text),
            ("description", Kind::Text),
            ("sort_order", Kind::I32),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("owner_id", Kind::Uuid),
            ("parent_id", Kind::Uuid),
            ("capacity", Kind::I32),
        ],
    },
    Table {
        name: "location_shares",
        columns: &[
            ("location_id", Kind::Uuid),
            ("user_id", Kind::Uuid),
            ("access", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "printers",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("model", Kind::Text),
            ("nozzle_diameter_mm", Kind::Dec),
            ("is_default", Kind::Bool),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("owner_id", Kind::Uuid),
            ("hardened_nozzle", Kind::Bool),
            ("power_w", Kind::I32),
        ],
    },
    Table {
        name: "filaments",
        columns: &[
            ("id", Kind::Uuid),
            ("brand_id", Kind::Uuid),
            ("material_id", Kind::Uuid),
            ("product_name", Kind::Text),
            ("color_name", Kind::Text),
            ("color_hex", Kind::Text),
            ("color_hex_secondary", Kind::Text),
            ("extra_color_hexes", Kind::Text),
            ("multi_color", Kind::Text),
            ("finish", Kind::Text),
            ("diameter_mm", Kind::Dec),
            ("nominal_weight_g", Kind::Dec),
            ("typical_tare_g", Kind::Dec),
            ("nozzle_temp_min_c", Kind::I16),
            ("nozzle_temp_max_c", Kind::I16),
            ("bed_temp_min_c", Kind::I16),
            ("bed_temp_max_c", Kind::I16),
            ("print_speed_min_mm_s", Kind::I16),
            ("print_speed_max_mm_s", Kind::I16),
            ("drying_temp_c", Kind::I16),
            ("drying_time_min", Kind::I32),
            ("density_g_cm3", Kind::Dec),
            ("td_value", Kind::Dec),
            ("is_abrasive", Kind::Bool),
            ("reorder_below", Kind::I32),
            ("source_url", Kind::Text),
            ("image_url", Kind::Text),
            ("spec_source", Kind::Text),
            ("scraped_at", Kind::Time),
            ("scrape_raw", Kind::Json),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("owner_id", Kind::Uuid),
        ],
    },
    Table {
        name: "reorder_skips",
        columns: &[("filament_id", Kind::Uuid), ("created_at", Kind::Time)],
    },
    Table {
        name: "filament_barcodes",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("code", Kind::Text),
            ("filament_id", Kind::Uuid),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "tuned_settings",
        columns: &[
            ("id", Kind::Uuid),
            ("filament_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("nozzle_temp_c", Kind::I16),
            ("first_layer_nozzle_temp_c", Kind::I16),
            ("bed_temp_c", Kind::I16),
            ("print_speed_mm_s", Kind::I16),
            ("max_volumetric_speed_mm3_s", Kind::Dec),
            ("flow_ratio", Kind::Dec),
            ("pressure_advance", Kind::Dec),
            ("retraction_length_mm", Kind::Dec),
            ("retraction_speed_mm_s", Kind::I16),
            ("fan_speed_pct", Kind::I16),
            ("drying_temp_c", Kind::I16),
            ("drying_time_min", Kind::I32),
            ("notes", Kind::Text),
            ("verified_at", Kind::Time),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("nozzle_diameter_mm", Kind::Dec),
        ],
    },
    Table {
        name: "spools",
        columns: &[
            ("id", Kind::Uuid),
            ("label_code", Kind::Text),
            ("filament_id", Kind::Uuid),
            ("location_id", Kind::Uuid),
            ("status", Kind::Text),
            ("initial_weight_g", Kind::Dec),
            ("remaining_weight_g", Kind::Dec),
            ("tare_weight_g", Kind::Dec),
            ("purchase_price", Kind::Dec),
            ("currency", Kind::Text),
            ("purchase_date", Kind::Date),
            ("vendor", Kind::Text),
            ("lot_number", Kind::Text),
            ("opened_at", Kind::Time),
            ("last_dried_at", Kind::Time),
            ("nfc_uid", Kind::Text),
            ("printer_tag", Kind::Text),
            ("emptied_at", Kind::Time),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("acquisition", Kind::Text),
            ("discounted", Kind::Bool),
            ("discount_note", Kind::Text),
            ("owner_id", Kind::Uuid),
            ("is_refill", Kind::Bool),
            ("spool_count", Kind::I32),
            ("favorite", Kind::Bool),
        ],
    },
    Table {
        name: "custom_fields",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("kind", Kind::Text),
            ("choices", Kind::Text),
            ("sort_order", Kind::I32),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "spool_custom_values",
        columns: &[
            ("field_id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("value", Kind::Text),
        ],
    },
    Table {
        name: "label_templates",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("design", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "spool_weight_events",
        columns: &[
            ("id", Kind::I64),
            ("spool_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("delta_g", Kind::Dec),
            ("weight_after_g", Kind::Dec),
            ("gross_reading_g", Kind::Dec),
            ("print_name", Kind::Text),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "humidity_readings",
        columns: &[
            ("id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("location_id", Kind::Uuid),
            ("measured_at", Kind::Time),
            ("humidity_pct", Kind::Dec),
            ("temperature_c", Kind::Dec),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "equipment",
        columns: &[
            ("id", Kind::Uuid),
            ("category", Kind::Text),
            ("kind", Kind::Text),
            ("name", Kind::Text),
            ("brand_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("model", Kind::Text),
            ("quantity", Kind::I32),
            ("retired", Kind::Bool),
            ("acquisition", Kind::Text),
            ("acquired_on", Kind::Date),
            ("acquired_from", Kind::Text),
            ("price", Kind::Dec),
            ("currency", Kind::Text),
            ("discounted", Kind::Bool),
            ("discount_note", Kind::Text),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("owner_id", Kind::Uuid),
            ("nozzle_diameter_mm", Kind::Dec),
            ("plate_surface", Kind::Text),
            ("installed", Kind::Bool),
            ("replace_after_hours", Kind::Dec),
            ("replace_after_g", Kind::Dec),
            ("replace_after_abrasive_g", Kind::Dec),
            ("wear_reset_at", Kind::Time),
        ],
    },
    Table {
        name: "equipment_installs",
        columns: &[
            ("id", Kind::Uuid),
            ("equipment_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("installed_at", Kind::Time),
            ("removed_at", Kind::Time),
        ],
    },
    Table {
        name: "drying_sessions",
        columns: &[
            ("id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("batch_id", Kind::Uuid),
            ("dryer_id", Kind::Uuid),
            ("temperature_c", Kind::I16),
            ("planned_min", Kind::I32),
            ("started_at", Kind::Time),
            ("ended_at", Kind::Time),
            ("ended_by", Kind::Text),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "photos",
        columns: &[
            ("id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("filament_id", Kind::Uuid),
            ("equipment_id", Kind::Uuid),
            ("file_name", Kind::Text),
            ("content_type", Kind::Text),
            ("size_bytes", Kind::I32),
            ("original_name", Kind::Text),
            ("caption", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "models",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("designer", Kind::Text),
            ("source_url", Kind::Text),
            ("license", Kind::Text),
            ("notes", Kind::Text),
            ("parent_id", Kind::Uuid),
            ("thumbnail", Kind::Text),
            ("library_path", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "model_tags",
        columns: &[("model_id", Kind::Uuid), ("tag", Kind::Text)],
    },
    Table {
        name: "model_files",
        columns: &[
            ("id", Kind::Uuid),
            ("model_id", Kind::Uuid),
            ("source", Kind::Text),
            ("file_name", Kind::Text),
            ("original_name", Kind::Text),
            ("format", Kind::Text),
            ("size_bytes", Kind::I64),
            ("sha256", Kind::Text),
            ("created_at", Kind::Time),
            ("print_info", Kind::Text),
        ],
    },
    Table {
        name: "projects",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("notes", Kind::Text),
            ("archived", Kind::Bool),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "prints",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("slicer", Kind::Text),
            ("printer_preset", Kind::Text),
            ("fingerprint", Kind::Text),
            ("created_at", Kind::Time),
            ("owner_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("project_id", Kind::Uuid),
            ("outcome", Kind::Text),
            ("duration_s", Kind::I32),
            ("model_id", Kind::Uuid),
            ("awaiting_print", Kind::Bool),
            ("started_at", Kind::Time),
            ("finished_at", Kind::Time),
            ("power_w", Kind::I32),
            ("power_rate", Kind::Dec),
            ("power_wh", Kind::Dec),
            ("power_cost", Kind::Dec),
            ("power_currency", Kind::Text),
        ],
    },
    Table {
        name: "print_slots",
        columns: &[
            ("print_id", Kind::Uuid),
            ("slot", Kind::I16),
            ("grams", Kind::Dec),
            ("profile_name", Kind::Text),
            ("filament_type", Kind::Text),
            ("color_hex", Kind::Text),
            ("status", Kind::Text),
            ("spool_id", Kind::Uuid),
            ("weight_event_id", Kind::I64),
            ("filament_id", Kind::Uuid),
            ("brand_name", Kind::Text),
            ("material_code", Kind::Text),
            ("color_name", Kind::Text),
            ("spool_color_hex", Kind::Text),
            ("cost", Kind::Dec),
            ("currency", Kind::Text),
            ("printer_slot", Kind::I16),
            ("printer_slot_label", Kind::Text),
            ("estimated_grams", Kind::Dec),
        ],
    },
    Table {
        name: "other_use",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("weight_event_id", Kind::I64),
            ("filament_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("grams", Kind::Dec),
            ("cost", Kind::Dec),
            ("currency", Kind::Text),
            ("brand_name", Kind::Text),
            ("material_code", Kind::Text),
            ("color_name", Kind::Text),
            ("color_hex", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "project_filaments",
        columns: &[
            ("id", Kind::Uuid),
            ("project_id", Kind::Uuid),
            ("filament_id", Kind::Uuid),
            ("grams", Kind::Dec),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "slicer_profiles",
        columns: &[
            ("name", Kind::Text),
            ("color_hex", Kind::Text),
            ("filament_id", Kind::Uuid),
            ("updated_at", Kind::Time),
            ("owner_id", Kind::Uuid),
        ],
    },
    // A printer's connection, but not its access code, password or API
    // key, which stays out of backups like the AI key.
    Table {
        name: "printer_connections",
        columns: &[
            ("printer_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("host", Kind::Text),
            ("serial", Kind::Text),
            ("username", Kind::Text),
            ("enabled", Kind::Bool),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "printer_slots",
        columns: &[
            ("printer_id", Kind::Uuid),
            ("slot", Kind::I16),
            ("spool_id", Kind::Uuid),
        ],
    },
    Table {
        name: "printer_nozzles",
        columns: &[
            ("printer_id", Kind::Uuid),
            ("tool", Kind::I16),
            ("diameter_mm", Kind::Dec),
        ],
    },
    // Where notifications go, but not the token.
    Table {
        name: "notification_channels",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("name", Kind::Text),
            ("url", Kind::Text),
            ("target", Kind::Text),
            ("on_low_stock", Kind::Bool),
            ("on_print_pending", Kind::Bool),
            ("on_drying_due", Kind::Bool),
            ("events", Kind::Text),
            ("enabled", Kind::Bool),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "notification_state",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("event_key", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "mqtt_inputs",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("topic", Kind::Text),
            ("kind", Kind::Text),
            ("spool_id", Kind::Uuid),
            ("location_id", Kind::Uuid),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "activity",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("actor_id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("print_id", Kind::Uuid),
            ("action", Kind::Text),
            ("subject", Kind::Text),
            ("detail", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
];

#[derive(Serialize, Deserialize)]
struct Data {
    format: String,
    version: u32,
    created_at: DateTime<Utc>,
    /// The database it came from, for the record.
    database: String,
    tables: BTreeMap<String, Vec<Map<String, Value>>>,
    /// Saved secrets, encrypted with the server's `SECRET_KEY`; none
    /// without one. A restore needs the same key to read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    secrets: Vec<SavedSecret>,
}

/// One encrypted secret of a backup: a column of `secrets::COLUMNS`, and
/// the row it's in (none for `app_settings`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedSecret {
    table: String,
    column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<Uuid>,
    value: String,
}

/// The encrypted secrets to put in a backup. Plain ones never go in.
async fn read_secrets(db: &Db) -> Result<Vec<SavedSecret>> {
    let mut out = Vec::new();
    if !crate::secrets::enabled() {
        return Ok(out);
    }
    for (table, id, column) in crate::secrets::COLUMNS {
        let sql = match id {
            Some(id) => format!("SELECT {id}, {column} FROM {table} WHERE {column} IS NOT NULL"),
            None => format!("SELECT {column} FROM {table} WHERE {column} IS NOT NULL"),
        };
        let kinds: &[Kind] = match id {
            Some(_) => &[Kind::Uuid, Kind::Text],
            None => &[Kind::Text],
        };
        for row in db.rows(q(sql), kinds).await? {
            let (row, value) = match row.as_slice() {
                [Arg::Uuid(Some(id)), Arg::Text(Some(v))] => (Some(*id), v.clone()),
                [Arg::Text(Some(v))] => (None, v.clone()),
                _ => continue,
            };
            if crate::secrets::is_sealed(&value) {
                out.push(SavedSecret {
                    table: table.to_string(),
                    column: column.to_string(),
                    row,
                    value,
                });
            }
        }
    }
    Ok(out)
}

/// A backup's secrets as they go into this database: each readable one,
/// encrypted with the key this server has now. One this server can't read
/// refuses the restore, unless it was asked to go without them.
fn usable_secrets(data: &Data, without: bool) -> AppResult<Vec<SavedSecret>> {
    let mut out = Vec::new();
    let mut unreadable = 0;
    for s in &data.secrets {
        let known = crate::secrets::COLUMNS
            .iter()
            .any(|(t, id, c)| *t == s.table && *c == s.column && id.is_some() == s.row.is_some());
        if !known {
            continue;
        }
        match crate::secrets::open(&s.value) {
            Some(plain) => out.push(SavedSecret {
                value: crate::secrets::seal(&plain),
                ..s.clone()
            }),
            None => unreadable += 1,
        }
    }
    if unreadable > 0 && !without {
        return Err(AppError::Conflict(format!(
            "This backup holds {unreadable} saved secrets (printer access codes, notification \
             tokens, passwords) encrypted with a SECRET_KEY that isn't the one this server has. \
             Set the key the backup was made with (as SECRET_KEY, or as SECRET_KEY_OLD next to \
             a new one) and restore again, or restore without the saved secrets and enter them \
             again afterwards."
        )));
    }
    Ok(out)
}

async fn write_secrets(tx: &mut Tx, secrets: &[SavedSecret]) -> Result<()> {
    for s in secrets {
        let Some((table, id, column)) = crate::secrets::COLUMNS
            .iter()
            .find(|(t, _, c)| *t == s.table && *c == s.column)
        else {
            continue;
        };
        let query = match (id, s.row) {
            (Some(id), Some(row)) => q(format!("UPDATE {table} SET {column} = $1 WHERE {id} = $2"))
                .bind(s.value.as_str())
                .bind(row),
            (None, None) => q(format!("UPDATE {table} SET {column} = $1")).bind(s.value.as_str()),
            _ => continue,
        };
        tx.run(query)
            .await
            .with_context(|| format!("restoring a saved secret in {table}"))?;
    }
    Ok(())
}

/// A backup file in `BACKUP_DIR`.
#[derive(Debug, Clone, Serialize)]
pub struct BackupFile {
    pub name: String,
    pub size_bytes: u64,
    pub created_at: DateTime<Utc>,
}

/// What a restore put back.
#[derive(Debug, Clone, Serialize)]
pub struct Restored {
    pub created_at: DateTime<Utc>,
    pub users: usize,
    pub spools: usize,
    pub photos: usize,
}

// -----------------------------------------------------------------------------
// Values
// -----------------------------------------------------------------------------

fn to_json(a: Arg) -> Value {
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

fn from_json(kind: Kind, v: &Value) -> Result<Arg> {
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

// -----------------------------------------------------------------------------
// Making a backup
// -----------------------------------------------------------------------------

/// Reads every table in one transaction that sees them all as of one
/// moment ([`Db::begin_snapshot`]), so the copy is consistent: a print
/// logged while the backup runs is in it whole or not at all.
async fn read_tables(db: &Db) -> Result<Data> {
    let mut tx = db.begin_snapshot().await?;
    let mut tables = BTreeMap::new();
    for t in TABLES {
        let cols: Vec<&str> = t.columns.iter().map(|(c, _)| *c).collect();
        let kinds: Vec<Kind> = t.columns.iter().map(|(_, k)| *k).collect();
        let sql = format!("SELECT {} FROM {}", cols.join(", "), t.name);
        let rows = tx
            .rows(q(sql), &kinds)
            .await
            .with_context(|| format!("reading {}", t.name))?;
        let rows = rows
            .into_iter()
            .map(|row| {
                cols.iter()
                    .map(|c| c.to_string())
                    .zip(row.into_iter().map(to_json))
                    .collect::<Map<_, _>>()
            })
            .collect();
        tables.insert(t.name.to_string(), rows);
    }
    drop(tx);
    Ok(Data {
        format: FORMAT.into(),
        version: VERSION,
        created_at: now(),
        database: db.backend().name().into(),
        tables,
        secrets: read_secrets(db).await?,
    })
}

/// A photo's file name, as Rollcall writes them: `<uuid>.<ext>`.
fn photo_name_ok(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, ext)| {
        Uuid::parse_str(stem).is_ok()
            && !ext.is_empty()
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

/// The uploaded model files and thumbnails, as `models/<file>`.
fn model_files(data: &Data) -> Vec<String> {
    let files = data
        .tables
        .get("model_files")
        .into_iter()
        .flatten()
        .filter(|r| r.get("source").and_then(Value::as_str) == Some("upload"));
    let names = files.filter_map(|r| r.get("file_name")?.as_str()).chain(
        data.tables
            .get("models")
            .into_iter()
            .flatten()
            .filter_map(|r| r.get("thumbnail")?.as_str()),
    );
    names
        .filter(|n| photo_name_ok(n))
        .map(|n| format!("models/{n}"))
        .collect()
}

/// Backup files are named for when they were made, in UTC.
pub fn backup_name_ok(name: &str) -> bool {
    name.strip_prefix("rollcall-backup-")
        .and_then(|r| r.strip_suffix(".zip"))
        .is_some_and(|stamp| {
            stamp.len() >= 15 && stamp.chars().all(|c| c.is_ascii_digit() || c == '-')
        })
}

/// Writes a new backup into `dir` and returns it.
pub async fn create(db: &Db, uploads: &Path, dir: &Path) -> Result<BackupFile> {
    let _busy = BUSY.lock().await;
    tokio::fs::create_dir_all(dir)
        .await
        .with_context(|| format!("creating BACKUP_DIR {}", dir.display()))?;
    let data = read_tables(db).await?;
    let mut photos: Vec<String> = data.tables["photos"]
        .iter()
        .filter_map(|r| r.get("file_name")?.as_str().map(str::to_string))
        .collect();
    photos.extend(model_files(&data));
    let mut name = format!(
        "rollcall-backup-{}.zip",
        data.created_at.format("%Y%m%d-%H%M%S")
    );
    let mut n = 1;
    while tokio::fs::try_exists(dir.join(&name))
        .await
        .unwrap_or(false)
    {
        n += 1;
        name = format!(
            "rollcall-backup-{}-{n}.zip",
            data.created_at.format("%Y%m%d-%H%M%S")
        );
    }
    let path = dir.join(&name);
    let partial = dir.join(format!(".{name}.partial"));
    let uploads = uploads.to_path_buf();
    let created_at = data.created_at;
    let written = partial.clone();
    tokio::task::spawn_blocking(move || write_zip(&written, &data, &uploads, &photos))
        .await?
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })?;
    tokio::fs::rename(&partial, &path).await?;
    let size_bytes = tokio::fs::metadata(&path).await?.len();
    tracing::info!("backup written to {}", path.display());
    Ok(BackupFile {
        name,
        size_bytes,
        created_at,
    })
}

fn write_zip(path: &Path, data: &Data, uploads: &Path, photos: &[String]) -> Result<()> {
    // Backups hold password hashes and saved secrets: owner-only.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let deflate = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(DATA_FILE, deflate)?;
    serde_json::to_writer(&mut zip, data)?;
    // Photos are compressed already.
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    // Model files are `models/<file>`, in a folder of their own.
    for name in photos {
        let zip_name = if name.starts_with("models/") {
            name.clone()
        } else {
            format!("photos/{name}")
        };
        match std::fs::File::open(uploads.join(name)) {
            Ok(mut f) => {
                zip.start_file(zip_name, stored)?;
                std::io::copy(&mut f, &mut zip)?;
            }
            Err(e) => tracing::warn!("backup: skipping {name}: {e}"),
        }
    }
    zip.finish()?.flush()?;
    Ok(())
}

/// The backups in `dir`, newest first.
pub async fn list(dir: &Path) -> Result<Vec<BackupFile>> {
    let mut out = Vec::new();
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().await?;
        if backup_name_ok(&name) && meta.is_file() {
            out.push(BackupFile {
                name,
                size_bytes: meta.len(),
                created_at: meta
                    .modified()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|_| now()),
            });
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.name.cmp(&a.name)));
    Ok(out)
}

/// Deletes all but the newest `keep` backups. Returns how many it deleted.
pub async fn prune(dir: &Path, keep: usize) -> Result<usize> {
    let all = list(dir).await?;
    let mut removed = 0;
    for b in all.iter().skip(keep) {
        tokio::fs::remove_file(dir.join(&b.name)).await?;
        removed += 1;
    }
    Ok(removed)
}

// -----------------------------------------------------------------------------
// Restoring
// -----------------------------------------------------------------------------

/// Replaces everything in the database, and the photos, with the backup at
/// `path`. Everyone is signed out. The backup is checked in full first, and
/// the rows go in as one transaction, so a bad file changes nothing.
pub async fn restore(db: &Db, uploads: &Path, path: &Path) -> AppResult<Restored> {
    restore_with(db, uploads, path, false).await
}

/// `restore`. A backup made with `SECRET_KEY` set holds the saved secrets
/// encrypted: with a different key here (or none) the restore is refused
/// before anything changes, unless `without_secrets`, which restores the
/// rest and leaves the secrets to be entered again.
pub async fn restore_with(
    db: &Db,
    uploads: &Path,
    path: &Path,
    without_secrets: bool,
) -> AppResult<Restored> {
    let _busy = BUSY.lock().await;
    let path = path.to_path_buf();
    // A file that isn't a usable backup is the caller's mistake (400).
    let invalid = |e: anyhow::Error| AppError::BadRequest(format!("{e:#}"));
    let (data, path) = tokio::task::spawn_blocking(move || read_data(&path).map(|d| (d, path)))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(invalid)?;
    let rows = check(&data).map_err(invalid)?;
    let secrets = usable_secrets(&data, without_secrets)?;

    let mut tx = db.begin().await?;
    write_tables(&mut tx, &rows).await?;
    write_secrets(&mut tx, &secrets).await?;

    // The photo files go in before the commit, so the rows never name a file
    // that isn't there. If the commit fails, the startup cleanup removes them.
    let uploads_dir = uploads.to_path_buf();
    let photos = tokio::task::spawn_blocking(move || extract_photos(&path, &uploads_dir))
        .await
        .map_err(anyhow::Error::from)??;
    tx.commit().await?;

    if let Err(e) = crate::repo::photos::remove_orphan_files(db, uploads).await {
        tracing::warn!("restore: could not clean up old photo files: {e}");
    }
    if let Err(e) = crate::repo::library::remove_orphan_files(db, uploads).await {
        tracing::warn!("restore: could not clean up old model files: {e}");
    }
    // A backup from before costs were kept with each print has none.
    if let Err(e) = crate::repo::snapshots::backfill(db).await {
        tracing::warn!("restore: could not record costs for older history: {e}");
    }
    let count = |t: &str| data.tables.get(t).map_or(0, Vec::len);
    let restored = Restored {
        created_at: data.created_at,
        users: count("users"),
        spools: count("spools"),
        photos,
    };
    tracing::info!(
        users = restored.users,
        spools = restored.spools,
        photos = restored.photos,
        "restored the backup from {}",
        data.created_at
    );
    Ok(restored)
}

/// The most a backup's data (every table, as JSON) unpacks to. It's read
/// whole, so a ZIP made to unpack to more can't fill the memory.
const MAX_DATA_BYTES: u64 = 512 * 1024 * 1024;

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    zip::ZipArchive::new(file).context("this isn't a Rollcall backup (not a zip file)")
}

fn read_data(path: &Path) -> Result<Data> {
    let mut zip = open_zip(path)?;
    let mut entry = zip
        .by_name(DATA_FILE)
        .map_err(|_| anyhow!("this isn't a Rollcall backup (no {DATA_FILE})"))?;
    // What it unpacks to is counted: the size the ZIP gives is only its word.
    let mut text = String::new();
    (&mut entry)
        .take(MAX_DATA_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_DATA_BYTES {
        bail!(
            "this backup's data is larger than Rollcall restores ({} MB)",
            MAX_DATA_BYTES / 1024 / 1024
        );
    }
    let data: Data = serde_json::from_str(&text).context("reading the backup's data")?;
    if data.format != FORMAT {
        bail!("this isn't a Rollcall backup");
    }
    if data.version > VERSION {
        bail!("this backup is from a newer version of Rollcall; update Rollcall first");
    }
    Ok(data)
}

/// Tables that older versions backed up and this one no longer has (phone
/// scanning). A backup that has them restores without them.
const RETIRED: &[&str] = &["barcodes"];

/// Each table's columns and rows, as values ready to insert.
type Rows = Vec<(&'static Table, Vec<&'static str>, Vec<Vec<Arg>>)>;

/// Turns the backup into values, refusing tables or columns this version
/// doesn't know. Columns the backup lacks get their defaults.
fn check(data: &Data) -> Result<Rows> {
    for name in data.tables.keys() {
        if !TABLES.iter().any(|t| t.name == name) && !RETIRED.contains(&name.as_str()) {
            bail!(
                "this backup has a table this version of Rollcall doesn't know ({name}); update Rollcall first"
            );
        }
    }
    let mut out = Vec::new();
    for t in TABLES {
        let rows = data
            .tables
            .get(t.name)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut present: HashSet<&str> = HashSet::new();
        for row in rows {
            for col in row.keys() {
                let Some((c, _)) = t.columns.iter().find(|(c, _)| c == col) else {
                    bail!(
                        "this backup has a column this version of Rollcall doesn't know ({}.{col}); update Rollcall first",
                        t.name
                    );
                };
                present.insert(c);
            }
        }
        let cols: Vec<(&'static str, Kind)> = t
            .columns
            .iter()
            .filter(|(c, _)| present.contains(c))
            .copied()
            .collect();
        let values = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                cols.iter()
                    .map(|(c, k)| {
                        from_json(*k, row.get(*c).unwrap_or(&Value::Null))
                            .with_context(|| format!("{} row {}, {c}", t.name, i + 1))
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        out.push((t, cols.iter().map(|(c, _)| *c).collect(), values));
    }
    let users = &out
        .iter()
        .find(|(t, ..)| t.name == "users")
        .expect("users")
        .2;
    if users.is_empty() {
        bail!("this backup has no accounts");
    }
    for row in data
        .tables
        .get("photos")
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let name = row.get("file_name").and_then(Value::as_str).unwrap_or("");
        if !photo_name_ok(name) {
            bail!("this backup has a photo with an unexpected file name ({name})");
        }
    }
    let model_rows = data
        .tables
        .get("model_files")
        .map(Vec::as_slice)
        .unwrap_or_default();
    for row in model_rows {
        let name = row.get("file_name").and_then(Value::as_str).unwrap_or("");
        let ok = match row.get("source").and_then(Value::as_str) {
            Some("upload") => photo_name_ok(name),
            _ => crate::model_files::safe_relative(name).is_some(),
        };
        if !ok {
            bail!("this backup has a model file with an unexpected name ({name})");
        }
    }
    for row in data
        .tables
        .get("models")
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if let Some(name) = row.get("thumbnail").and_then(Value::as_str)
            && !photo_name_ok(name)
        {
            bail!("this backup has a model picture with an unexpected name ({name})");
        }
    }
    Ok(out)
}

async fn write_tables(tx: &mut Tx, rows: &Rows) -> Result<()> {
    let backend = tx.backend();
    tx.run(q("DELETE FROM sessions")).await?;
    for (t, ..) in rows.iter().rev() {
        if t.name != "app_settings" {
            tx.run(q(format!("DELETE FROM {}", t.name)))
                .await
                .with_context(|| format!("emptying {}", t.name))?;
        }
    }
    for (t, cols, values) in rows {
        if values.is_empty() {
            continue;
        }
        let sql = if t.name == "app_settings" {
            let sets: Vec<String> = cols
                .iter()
                .enumerate()
                .map(|(i, c)| format!("{c} = ${}", i + 1))
                .collect();
            format!("UPDATE app_settings SET {}", sets.join(", "))
        } else {
            let marks: Vec<String> = (1..=cols.len()).map(|i| format!("${i}")).collect();
            // PostgreSQL makes its own ids for weight events unless told not to.
            let overriding = if backend == Backend::Postgres && t.name == "spool_weight_events" {
                " OVERRIDING SYSTEM VALUE"
            } else {
                ""
            };
            format!(
                "INSERT INTO {} ({}){overriding} VALUES ({})",
                t.name,
                cols.join(", "),
                marks.join(", ")
            )
        };
        for (i, row) in values.iter().enumerate() {
            let mut query = q(sql.clone());
            for v in row {
                query = query.bind(v.clone());
            }
            tx.run(query)
                .await
                .with_context(|| format!("restoring {} row {}", t.name, i + 1))?;
        }
    }
    if backend == Backend::Postgres {
        tx.run(q(
            "SELECT setval(pg_get_serial_sequence('spool_weight_events', 'id'), \
             coalesce((SELECT max(id) FROM spool_weight_events), 0) + 1, false)",
        ))
        .await?;
    }
    settle_roles(tx, rows).await?;
    Ok(())
}

/// A backup from before accounts had roles says only who is an admin, and
/// its accounts would all come back as members: its admins get their role
/// from `is_admin`, and everyone else is a member. Either way `is_admin`
/// then says what the role says, as it does everywhere else. (API tokens
/// from such a backup come back with full access, as they had.)
async fn settle_roles(tx: &mut Tx, rows: &Rows) -> Result<()> {
    let has_roles = rows
        .iter()
        .any(|(t, cols, _)| t.name == "users" && cols.contains(&"role"));
    if !has_roles {
        tx.run(q("UPDATE users SET role = 'admin' WHERE is_admin"))
            .await
            .context("giving the backup's admins their role")?;
    }
    tx.run(q("UPDATE users SET is_admin = $1 WHERE role = 'admin'").bind(true))
        .await?;
    tx.run(q("UPDATE users SET is_admin = $1 WHERE role <> 'admin'").bind(false))
        .await?;
    Ok(())
}

/// Writes the backup's photos into `uploads`. Returns how many.
fn extract_photos(path: &Path, uploads: &Path) -> Result<usize> {
    std::fs::create_dir_all(uploads)?;
    let mut zip = open_zip(path)?;
    let mut n = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        // A name that isn't valid text can't be one of ours.
        let Ok(full) = entry.name() else { continue };
        let (dir, name) = if let Some(n) = full.strip_prefix("photos/") {
            (uploads.to_path_buf(), n.to_string())
        } else if let Some(n) = full.strip_prefix("models/") {
            (uploads.join("models"), n.to_string())
        } else {
            continue;
        };
        if !photo_name_ok(&name) || !entry.is_file() {
            continue;
        }
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(&name);
        let tmp = dir.join(format!(".{name}.restoring"));
        let mut out = std::fs::File::create(&tmp)?;
        std::io::copy(&mut entry, &mut out)?;
        out.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        n += 1;
    }
    Ok(n)
}

// -----------------------------------------------------------------------------
// Settings and the schedule
// -----------------------------------------------------------------------------

/// How often Rollcall backs up by itself, and how many backups it keeps.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct BackupSettings {
    pub enabled: bool,
    pub interval_hours: i32,
    pub keep: i32,
    #[serde(default, skip_deserializing)]
    pub last_backup_at: Option<DateTime<Utc>>,
    /// Why the automatic backup has been failing, and since when; None
    /// once one works.
    #[serde(default, skip_deserializing)]
    pub last_error: Option<String>,
    #[serde(default, skip_deserializing)]
    pub last_error_at: Option<DateTime<Utc>>,
}

pub async fn settings(db: &Db) -> AppResult<BackupSettings> {
    Ok(db
        .one(q(
            "SELECT backup_enabled AS enabled, backup_interval_hours AS interval_hours, \
             backup_keep AS keep, last_backup_at, last_backup_error AS last_error, \
             last_backup_error_at AS last_error_at FROM app_settings",
        ))
        .await?)
}

/// Notes that the automatic backup failed. The time is the first failure
/// since one worked, so a backup that fails every minute is one thing to
/// tell, not one a minute.
async fn failed(db: &Db, why: &str) -> AppResult<()> {
    let why: String = why.chars().take(500).collect();
    db.run(
        q("UPDATE app_settings SET last_backup_error = $1, \
           last_backup_error_at = coalesce(last_backup_error_at, $2)")
        .bind(why)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// Tells the admins' open pages, and the notifications, that the backups
/// changed.
async fn announce(db: &Db, events: &crate::events::Events) {
    let admins: Vec<Uuid> = db
        .column(q("SELECT id FROM users WHERE is_admin"))
        .await
        .unwrap_or_default();
    events.send(crate::events::Change {
        topic: "backups".into(),
        client: None,
        users: admins,
    });
}

pub async fn update_settings(db: &Db, s: &BackupSettings) -> AppResult<BackupSettings> {
    if !(1..=720).contains(&s.interval_hours) {
        return Err(AppError::BadRequest("back up every 1 to 720 hours".into()));
    }
    if !(1..=365).contains(&s.keep) {
        return Err(AppError::BadRequest("keep 1 to 365 backups".into()));
    }
    db.run(
        q("UPDATE app_settings SET backup_enabled = $1, backup_interval_hours = $2, backup_keep = $3, updated_at = $4")
            .bind(s.enabled)
            .bind(s.interval_hours)
            .bind(s.keep)
            .bind(now()),
    )
    .await?;
    settings(db).await
}

/// Makes a backup now, notes the time, and deletes the oldest beyond `keep`.
pub async fn run_now(db: &Db, uploads: &Path, dir: &Path) -> Result<BackupFile> {
    let file = create(db, uploads, dir).await?;
    db.run(
        q(
            "UPDATE app_settings SET last_backup_at = $1, last_backup_error = NULL, \
           last_backup_error_at = NULL",
        )
        .bind(file.created_at),
    )
    .await?;
    let keep = settings(db).await.map(|s| s.keep).unwrap_or(7);
    let removed = prune(dir, usize::try_from(keep).unwrap_or(7)).await?;
    if removed > 0 {
        tracing::info!("deleted {removed} old backups");
    }
    Ok(file)
}

/// Checks every minute whether a backup is due, until the server shuts
/// down. A backup that's being made then isn't cut off here.
pub fn spawn_schedule(db: Db, uploads: PathBuf, dir: PathBuf, events: crate::events::Events) {
    tokio::spawn(async move {
        let closed = events.closed();
        tokio::pin!(closed);
        // The first check is a minute after startup, not during it.
        let mut tick = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_secs(60),
            Duration::from_secs(60),
        );
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = &mut closed => break,
                _ = tick.tick() => {}
            }
            let s = match settings(&db).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!("backup schedule: {e}");
                    continue;
                }
            };
            // Nothing to keep before the first account exists.
            let empty = matches!(
                db.scalar::<i64>(q("SELECT count(*) FROM users")).await,
                Ok(0)
            );
            let due = s.enabled
                && !empty
                && s.last_backup_at.is_none_or(|last| {
                    now() - last >= chrono::Duration::hours(i64::from(s.interval_hours))
                });
            if !due {
                continue;
            }
            let result = run_now(&db, &uploads, &dir).await;
            crate::metrics::task("backup", result.is_ok());
            if let Err(e) = &result {
                tracing::error!("automatic backup failed: {e:#}");
                if let Err(e) = failed(&db, &format!("{e:#}")).await {
                    tracing::warn!("backup schedule: {e}");
                }
            }
            announce(&db, &events).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(tables: &[&str]) -> Data {
        Data {
            format: "rollcall".into(),
            version: 1,
            created_at: Utc::now(),
            database: "sqlite".into(),
            tables: tables.iter().map(|t| (t.to_string(), Vec::new())).collect(),
            secrets: Vec::new(),
        }
    }

    #[test]
    fn retired_tables_are_skipped() {
        // These backups have no accounts, so both fail, but only the
        // unknown table is refused for being unknown.
        let unknown = |tables: &[&str]| match check(&data(tables)) {
            Ok(_) => false,
            Err(e) => e.to_string().contains("doesn't know"),
        };
        assert!(!unknown(&["spools", "barcodes"]));
        assert!(unknown(&["spools", "mystery"]));
    }
}
