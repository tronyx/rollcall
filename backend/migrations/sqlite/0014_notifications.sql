-- Notifications: where to send them (ntfy, a webhook, email, Home
-- Assistant, Slack, Discord, Telegram, Pushover, Gotify) and which events. The token is left out of backups.
CREATE TABLE notification_channels (
    id                BLOB PRIMARY KEY,
    owner_id          BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind              TEXT NOT NULL CHECK (kind IN ('ntfy', 'webhook', 'email', 'home_assistant', 'slack', 'discord', 'telegram', 'pushover', 'gotify')),
    name              TEXT NOT NULL CHECK (length(trim(name)) > 0),
    url               TEXT,
    token             TEXT,
    target            TEXT,
    on_low_stock      BOOLEAN NOT NULL DEFAULT 1,
    on_print_pending  BOOLEAN NOT NULL DEFAULT 1,
    on_drying_due     BOOLEAN NOT NULL DEFAULT 1,
    enabled           BOOLEAN NOT NULL DEFAULT 1,
    last_sent_at      TEXT,
    last_error        TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX notification_channels_owner_idx ON notification_channels (owner_id);

-- What has been told already, so each low spool or waiting print is told
-- once; the row goes when the condition does.
CREATE TABLE notification_state (
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    event_key   TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (owner_id, event_key)
);

-- A scale's NFC reader may only see the tag's serial number.
ALTER TABLE spools ADD COLUMN nfc_uid TEXT;
CREATE INDEX spools_nfc_uid_idx ON spools (owner_id, nfc_uid);

-- Server-wide: the mail server for email notifications, and the MQTT
-- broker Home Assistant listens on. Passwords stay out of backups.
ALTER TABLE app_settings ADD COLUMN smtp_host TEXT;
ALTER TABLE app_settings ADD COLUMN smtp_port INTEGER;
ALTER TABLE app_settings ADD COLUMN smtp_security TEXT NOT NULL DEFAULT 'starttls'
    CHECK (smtp_security IN ('starttls', 'tls', 'none'));
ALTER TABLE app_settings ADD COLUMN smtp_username TEXT;
ALTER TABLE app_settings ADD COLUMN smtp_password TEXT;
ALTER TABLE app_settings ADD COLUMN smtp_from TEXT;
ALTER TABLE app_settings ADD COLUMN mqtt_enabled BOOLEAN NOT NULL DEFAULT 0;
ALTER TABLE app_settings ADD COLUMN mqtt_host TEXT;
ALTER TABLE app_settings ADD COLUMN mqtt_port INTEGER;
ALTER TABLE app_settings ADD COLUMN mqtt_username TEXT;
ALTER TABLE app_settings ADD COLUMN mqtt_password TEXT;
ALTER TABLE app_settings ADD COLUMN mqtt_prefix TEXT NOT NULL DEFAULT 'homeassistant';
