-- More to be told about: each channel lists the extra events it wants
-- (print_finished, print_failed, printer_offline, printer_error,
-- humidity_high, spool_emptied, drying_finished, backup_failed, backup_ok,
-- update_available), separated by commas. The channels that are there
-- already only gain a failed backup, so they don't get louder by themselves.
ALTER TABLE notification_channels ADD COLUMN events TEXT NOT NULL DEFAULT '';
UPDATE notification_channels SET events = 'backup_failed';

-- A humidity reading over this is told; empty tells none.
ALTER TABLE user_settings ADD COLUMN humidity_alert_pct NUMERIC
    CHECK (humidity_alert_pct BETWEEN 0 AND 100);

-- The MQTT broker over TLS: `on` checks its certificate (against `mqtt_ca`
-- when one is given, else the usual authorities), `insecure` encrypts
-- without checking. And how the last automatic backup failed, to tell it.
ALTER TABLE app_settings ADD COLUMN mqtt_tls TEXT NOT NULL DEFAULT 'off'
    CHECK (mqtt_tls IN ('off', 'on', 'insecure'));
ALTER TABLE app_settings ADD COLUMN mqtt_ca TEXT;
ALTER TABLE app_settings ADD COLUMN last_backup_error TEXT;
ALTER TABLE app_settings ADD COLUMN last_backup_error_at TEXT;
