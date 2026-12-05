-- Printer connections: Rollcall follows a printer over its own local API
-- (Bambu Lab over MQTT; Moonraker and PrusaLink to follow) and logs each
-- print by itself. A printer
-- has at most one connection. The secret (an access code, password or API
-- key) is left out of backups.

CREATE TABLE printer_connections (
    printer_id  BLOB PRIMARY KEY REFERENCES printers (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('bambu', 'moonraker', 'prusalink')),
    host        TEXT NOT NULL CHECK (length(trim(host)) > 0),
    serial      TEXT,
    username    TEXT,
    secret      TEXT,
    enabled     BOOLEAN NOT NULL DEFAULT 1,
    job_key     TEXT,
    job_logged  BOOLEAN NOT NULL DEFAULT 0,
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);

CREATE TABLE printer_slots (
    printer_id  BLOB NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    slot        INTEGER NOT NULL CHECK (slot >= 0),
    spool_id    BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    PRIMARY KEY (printer_id, slot)
);
CREATE INDEX printer_slots_spool_idx ON printer_slots (spool_id);

ALTER TABLE prints ADD COLUMN printer_id BLOB REFERENCES printers (id) ON DELETE SET NULL;
