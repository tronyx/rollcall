//! What a backup holds: every table and its columns, and what is left out on
//! purpose.

use crate::db::Kind;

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
    // Browsers accounts signed in on: a restore signs everyone out, so
    // they'll be remembered again at the next sign-in.
    ("known_devices", "*"),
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
    // How copying to the remote storage last went, on this server.
    ("app_settings", "backup_remote_last_at"),
    ("app_settings", "backup_remote_last_name"),
    ("app_settings", "backup_remote_last_error"),
    ("app_settings", "backup_remote_last_error_at"),
    // How far the daily clean-up has thinned this server's humidity
    // readings: a restore forgets it, and the next clean-up starts over.
    ("app_settings", "humidity_thinned_before"),
    ("app_settings", "humidity_thinned_at"),
    // How the checks of this server's backup files went.
    ("backup_checks", "*"),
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
    ("app_settings", "backup_password"),
    ("app_settings", "backup_remote_secret_key"),
    ("notification_channels", "token"),
    ("notification_channels", "url"),
    ("printer_connections", "secret"),
    ("etsy_accounts", "shared_secret"),
    ("etsy_accounts", "access_token"),
    ("etsy_accounts", "refresh_token"),
    // An order's version only tells pages apart: a restore starts it at 1.
    ("orders", "version"),
    // When the Etsy orders were last read, and how it went.
    ("etsy_accounts", "synced_at"),
    ("etsy_accounts", "last_error"),
    // How a channel's last message went.
    ("notification_channels", "last_sent_at"),
    ("notification_channels", "last_error"),
    // The print a printer is on right now, and whether it was logged.
    ("printer_connections", "job_key"),
    ("printer_connections", "job_logged"),
    ("printer_connections", "job_started_at"),
    ("printer_connections", "job_trays"),
    // A helper's pairing code, good for ten minutes. A helper that was
    // still waiting to be paired has nothing else, and a restore drops it.
    ("helpers", "code_hash"),
    ("helpers", "code_expires_at"),
    // The keys of helpers that were removed. A restore keeps this table
    // and drops any helper in the backup whose key is on it, so a backup
    // made before a removal can't make a revoked key work again.
    ("removed_helper_keys", "*"),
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
        name: "spoolman_tokens",
        columns: &[
            ("id", Kind::Uuid),
            ("user_id", Kind::Uuid),
            ("name", Kind::Text),
            ("token_hash", Kind::Bytes),
            ("created_at", Kind::Time),
            ("last_used_at", Kind::Time),
            ("client", Kind::Text),
            ("expires_at", Kind::Time),
        ],
    },
    // Before `printer_connections`, which points at it. The key is kept as
    // its SHA-256, like the tokens above, so a paired helper still connects
    // after a restore.
    Table {
        name: "helpers",
        columns: &[
            ("id", Kind::Uuid),
            ("name", Kind::Text),
            ("key_hash", Kind::Bytes),
            ("platform", Kind::Text),
            ("version", Kind::Text),
            ("protocol", Kind::I32),
            ("created_by", Kind::Uuid),
            ("created_at", Kind::Time),
            ("last_seen_at", Kind::Time),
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
            ("backup_check_after", Kind::Bool),
            // Where backups are copied to, but not the secret key.
            ("backup_remote_enabled", Kind::Bool),
            ("backup_remote_endpoint", Kind::Text),
            ("backup_remote_region", Kind::Text),
            ("backup_remote_bucket", Kind::Text),
            ("backup_remote_prefix", Kind::Text),
            ("backup_remote_access_key", Kind::Text),
            ("backup_remote_path_style", Kind::Bool),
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
            // Settings › Logging's files (the level isn't saved).
            ("log_rotation", Kind::Text),
            ("log_keep", Kind::I32),
            // Settings › Data kept.
            ("activity_keep_days", Kind::I32),
            ("humidity_full_days", Kind::I32),
            // Settings › Exchange rates: whether the daily fetch runs.
            ("exchange_rates_fetch", Kind::Bool),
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
            ("orders_enabled", Kind::Bool),
            ("invoice_business_name", Kind::Text),
            ("invoice_business_details", Kind::Text),
            ("invoice_logo", Kind::Text),
            ("invoice_note", Kind::Text),
            ("invoice_reply_to", Kind::Text),
            ("invoice_email_subject", Kind::Text),
            ("invoice_email_message", Kind::Text),
            ("share_filaments", Kind::Bool),
            ("stocktake_flag_months", Kind::I32),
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
            ("filament_slots", Kind::I32),
            ("build_x_mm", Kind::I32),
            ("build_y_mm", Kind::I32),
            ("build_z_mm", Kind::I32),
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
            ("last_checked_at", Kind::Time),
        ],
    },
    Table {
        name: "spool_tags",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("uid", Kind::Text),
            ("spool_id", Kind::Uuid),
            ("created_at", Kind::Time),
        ],
    },
    // The numbers the Spoolman-compatible API shows for spools, filaments
    // and brands, so a printer's spool ids still hold after a restore.
    Table {
        name: "spoolman_spool_ids",
        columns: &[("id", Kind::I64), ("spool_id", Kind::Uuid)],
    },
    Table {
        name: "spoolman_filament_ids",
        columns: &[("id", Kind::I64), ("filament_id", Kind::Uuid)],
    },
    Table {
        name: "spoolman_vendor_ids",
        columns: &[("id", Kind::I64), ("brand_id", Kind::Uuid)],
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
            ("nozzle_hardened", Kind::Bool),
            ("replace_after_hours", Kind::Dec),
            ("replace_after_g", Kind::Dec),
            ("replace_after_abrasive_g", Kind::Dec),
            ("wear_reset_at", Kind::Time),
            ("keep_at_least", Kind::I32),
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
    // Exchange rates, typed and fetched, so typed ones survive a restore.
    // Older backups have none: a restore leaves the table empty, and the
    // daily fetch fills it again.
    Table {
        name: "exchange_rates",
        columns: &[
            ("currency", Kind::Text),
            ("source", Kind::Text),
            ("rate", Kind::Dec),
            ("rate_date", Kind::Date),
            ("updated_at", Kind::Time),
        ],
    },
    // Older backups have neither: a restore leaves them empty.
    Table {
        name: "maintenance_tasks",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("name", Kind::Text),
            ("every_hours", Kind::I32),
            ("every_days", Kind::I32),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "maintenance_log",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("task_id", Kind::Uuid),
            ("equipment_id", Kind::Uuid),
            ("done_at", Kind::Time),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "dryers",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("model", Kind::Text),
            ("slots", Kind::I32),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
        ],
    },
    Table {
        name: "drying_sessions",
        columns: &[
            ("id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("batch_id", Kind::Uuid),
            ("dryer_id", Kind::Uuid),
            ("slot", Kind::I32),
            ("dryer_name", Kind::Text),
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
            ("print_printer", Kind::Text),
            ("print_nozzle_mm", Kind::Text),
            ("print_layer_mm", Kind::Text),
            ("print_bed_type", Kind::Text),
            ("print_settings_read", Kind::Bool),
            ("size_x_mm", Kind::Dec),
            ("size_y_mm", Kind::Dec),
            ("size_z_mm", Kind::Dec),
            ("size_read", Kind::Bool),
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
            ("failure_reason", Kind::Text),
            ("failure_note", Kind::Text),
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
            ("pieces", Kind::I32),
            ("objects", Kind::I32),
            ("objects_skipped", Kind::I32),
            ("skipped_grams", Kind::Dec),
            ("skipped_at", Kind::I32),
            ("printing_on", Kind::Uuid),
        ],
    },
    Table {
        name: "photos",
        columns: &[
            ("id", Kind::Uuid),
            ("spool_id", Kind::Uuid),
            ("filament_id", Kind::Uuid),
            ("equipment_id", Kind::Uuid),
            ("print_id", Kind::Uuid),
            ("printer_id", Kind::Uuid),
            ("dryer_id", Kind::Uuid),
            ("file_name", Kind::Text),
            ("content_type", Kind::Text),
            ("size_bytes", Kind::I32),
            ("original_name", Kind::Text),
            ("caption", Kind::Text),
            ("created_at", Kind::Time),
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
        name: "print_queue",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("model_id", Kind::Uuid),
            ("plate", Kind::I32),
            ("copies", Kind::I32),
            ("printer_id", Kind::Uuid),
            ("position", Kind::I32),
            ("done_by_hand", Kind::I32),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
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
    // key, which stays out of backups like the AI key. The key a Bambu Lab
    // printer is held to is in: it's the hash of a public key, no secret,
    // and a restore that forgot it would trust whatever answers next. That
    // it lost its helper is in too: a restore that forgot it would let the
    // connection be turned on again as a direct one, unchosen. Whether it
    // was on before goes with that.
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
            ("cert_pin", Kind::Text),
            ("cert_seen", Kind::Text),
            ("helper_id", Kind::Uuid),
            ("helper_removed", Kind::Bool),
            ("enabled_before_removal", Kind::Bool),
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
    // Notification channels, but not their address or token: those are
    // saved secrets.
    Table {
        name: "notification_channels",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("name", Kind::Text),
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
    Table {
        name: "etsy_accounts",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("keystring", Kind::Text),
            ("token_expires_at", Kind::Time),
            ("shop_id", Kind::Text),
            ("shop_name", Kind::Text),
            ("auto_sync", Kind::Bool),
            ("synced_until", Kind::Time),
            ("created_at", Kind::Time),
        ],
    },
    // The Etsy receipts whose orders were deleted, so they don't come in
    // again. Older backups have none: a restore leaves the table empty.
    Table {
        name: "etsy_deleted_receipts",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("receipt_id", Kind::Text),
            ("deleted_at", Kind::Time),
        ],
    },
    // Who each shop is shared with.
    Table {
        name: "shop_members",
        columns: &[
            ("user_id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("role", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    // The invites into each shop that wait for an answer. Older backups
    // have none: a restore leaves the table empty.
    Table {
        name: "shop_invites",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("user_id", Kind::Uuid),
            ("role", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
    // How many order numbers each shop has given out. Older backups have
    // none: new orders then number on from the highest one.
    Table {
        name: "order_numbers",
        columns: &[("owner_id", Kind::Uuid), ("last_number", Kind::I32)],
    },
    // The Shop's history of changes to orders and payments. Older backups
    // have none: a restore leaves it empty.
    Table {
        name: "shop_history",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("actor_id", Kind::Uuid),
            ("via", Kind::Text),
            ("at", Kind::Time),
            ("entity", Kind::Text),
            ("entity_id", Kind::Uuid),
            ("order_id", Kind::Uuid),
            ("action", Kind::Text),
            ("changes", Kind::Text),
        ],
    },
    Table {
        name: "payment_methods",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("details", Kind::Text),
            ("surcharge_pct", Kind::Dec),
            ("surcharge_flat", Kind::Dec),
            ("recommended", Kind::Bool),
            ("on_invoices", Kind::Bool),
            ("sort_order", Kind::I32),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "customers",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("name", Kind::Text),
            ("email", Kind::Text),
            ("phone", Kind::Text),
            ("address", Kind::Text),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("etsy_buyer_id", Kind::Text),
            ("archived_at", Kind::Time),
            ("kind", Kind::Text),
            ("company", Kind::Text),
        ],
    },
    Table {
        name: "customer_addresses",
        columns: &[
            ("id", Kind::Uuid),
            ("customer_id", Kind::Uuid),
            ("label", Kind::Text),
            ("recipient", Kind::Text),
            ("line1", Kind::Text),
            ("line2", Kind::Text),
            ("city", Kind::Text),
            ("region", Kind::Text),
            ("postal_code", Kind::Text),
            ("country", Kind::Text),
            ("created_at", Kind::Time),
            ("archived_at", Kind::Time),
            ("country_code", Kind::Text),
            ("ships_default", Kind::Bool),
            ("bills_default", Kind::Bool),
        ],
    },
    Table {
        name: "customer_sources",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("source", Kind::Text),
            ("external_id", Kind::Text),
            ("customer_id", Kind::Uuid),
        ],
    },
    Table {
        name: "customer_tags",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("customer_id", Kind::Uuid),
            ("tag", Kind::Text),
        ],
    },
    Table {
        name: "customer_not_same",
        columns: &[
            ("owner_id", Kind::Uuid),
            ("a", Kind::Uuid),
            ("b", Kind::Uuid),
        ],
    },
    Table {
        name: "orders",
        columns: &[
            ("id", Kind::Uuid),
            ("owner_id", Kind::Uuid),
            ("number", Kind::I32),
            ("customer_id", Kind::Uuid),
            ("status", Kind::Text),
            ("source", Kind::Text),
            ("external_ref", Kind::Text),
            ("currency", Kind::Text),
            ("discount", Kind::Dec),
            ("shipping", Kind::Dec),
            ("tax", Kind::Dec),
            ("due_date", Kind::Date),
            ("paid_at", Kind::Time),
            ("shipped_at", Kind::Time),
            ("carrier", Kind::Text),
            ("tracking", Kind::Text),
            ("notes", Kind::Text),
            ("created_at", Kind::Time),
            ("updated_at", Kind::Time),
            ("address_id", Kind::Uuid),
            ("invoice_note", Kind::Text),
            ("delivery_method", Kind::Text),
            ("etsy_state", Kind::Text),
            ("ordered_on", Kind::Date),
            ("archived_at", Kind::Time),
            ("customer_details", Kind::Text),
            ("billing_address_id", Kind::Uuid),
        ],
    },
    Table {
        name: "order_payments",
        columns: &[
            ("id", Kind::Uuid),
            ("order_id", Kind::Uuid),
            ("amount", Kind::Dec),
            ("method", Kind::Text),
            ("paid_on", Kind::Date),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
            ("kind", Kind::Text),
            ("voided_at", Kind::Time),
            ("voided_by", Kind::Uuid),
        ],
    },
    Table {
        name: "order_items",
        columns: &[
            ("id", Kind::Uuid),
            ("order_id", Kind::Uuid),
            ("sort_order", Kind::I32),
            ("description", Kind::Text),
            ("model_id", Kind::Uuid),
            ("filament_id", Kind::Uuid),
            ("quantity", Kind::I32),
            ("unit_price", Kind::Dec),
            ("notes", Kind::Text),
            ("printed_by_hand", Kind::I32),
            ("plates", Kind::I32),
        ],
    },
    // The invoice and quote PDFs given out: the files go in the backup's
    // documents/ folder.
    Table {
        name: "order_documents",
        columns: &[
            ("id", Kind::Uuid),
            ("order_id", Kind::Uuid),
            ("kind", Kind::Text),
            ("number", Kind::I32),
            ("file_name", Kind::Text),
            ("size", Kind::I64),
            ("sent_to", Kind::Text),
            ("actor_id", Kind::Uuid),
            ("created_at", Kind::Time),
        ],
    },
    Table {
        name: "order_item_prints",
        columns: &[
            ("item_id", Kind::Uuid),
            ("print_id", Kind::Uuid),
            ("pieces", Kind::I32),
        ],
    },
    Table {
        name: "order_events",
        columns: &[
            ("id", Kind::Uuid),
            ("order_id", Kind::Uuid),
            ("status", Kind::Text),
            ("note", Kind::Text),
            ("created_at", Kind::Time),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// "Only this spool" copies a filament's tuned settings column by
    /// column: a column added to the table must be added to the copy.
    #[test]
    fn a_tuned_settings_copy_keeps_every_column() {
        let table = TABLES.iter().find(|t| t.name == "tuned_settings").unwrap();
        let columns: Vec<&str> = table
            .columns
            .iter()
            .map(|c| c.0)
            .filter(|c| !["id", "filament_id"].contains(c))
            .collect();
        assert_eq!(columns, crate::repo::filaments::TUNED_COPIED);
    }
}
