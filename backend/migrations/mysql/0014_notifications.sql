-- Notifications: where to send them (ntfy, a webhook, email, Home
-- Assistant, Slack, Discord, Telegram, Pushover, Gotify) and which events. The token is left out of backups.
CREATE TABLE notification_channels (
    id                BINARY(16) PRIMARY KEY,
    owner_id          BINARY(16) NOT NULL,
    kind              VARCHAR(20) NOT NULL CHECK (kind IN ('ntfy', 'webhook', 'email', 'home_assistant', 'slack', 'discord', 'telegram', 'pushover', 'gotify')),
    name              VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    url               VARCHAR(1000),
    token             TEXT,
    target            VARCHAR(500),
    on_low_stock      BOOLEAN NOT NULL DEFAULT true,
    on_print_pending  BOOLEAN NOT NULL DEFAULT true,
    on_drying_due     BOOLEAN NOT NULL DEFAULT true,
    enabled           BOOLEAN NOT NULL DEFAULT true,
    last_sent_at      DATETIME(6),
    last_error        TEXT,
    created_at        DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY notification_channels_owner_idx (owner_id),
    CONSTRAINT notification_channels_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- What has been told already, so each low spool or waiting print is told
-- once; the row goes when the condition does.
CREATE TABLE notification_state (
    owner_id    BINARY(16) NOT NULL,
    event_key   VARCHAR(200) NOT NULL,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (owner_id, event_key),
    CONSTRAINT notification_state_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- A scale's NFC reader may only see the tag's serial number.
ALTER TABLE spools ADD COLUMN nfc_uid VARCHAR(64);
CREATE INDEX spools_nfc_uid_idx ON spools (owner_id, nfc_uid);

-- Server-wide: the mail server for email notifications, and the MQTT
-- broker Home Assistant listens on. Passwords stay out of backups.
ALTER TABLE app_settings
    ADD COLUMN smtp_host VARCHAR(255),
    ADD COLUMN smtp_port INTEGER,
    ADD COLUMN smtp_security VARCHAR(10) NOT NULL DEFAULT 'starttls' CHECK (smtp_security IN ('starttls', 'tls', 'none')),
    ADD COLUMN smtp_username VARCHAR(255),
    ADD COLUMN smtp_password TEXT,
    ADD COLUMN smtp_from VARCHAR(255),
    ADD COLUMN mqtt_enabled BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN mqtt_host VARCHAR(255),
    ADD COLUMN mqtt_port INTEGER,
    ADD COLUMN mqtt_username VARCHAR(255),
    ADD COLUMN mqtt_password TEXT,
    ADD COLUMN mqtt_prefix VARCHAR(100) NOT NULL DEFAULT 'homeassistant';
