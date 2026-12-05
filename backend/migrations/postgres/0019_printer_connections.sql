-- Printer connections: Rollcall follows a printer over its own local API
-- (Bambu Lab over MQTT; Moonraker and PrusaLink to follow) and logs each
-- print by itself. A printer
-- has at most one connection. The secret (an access code, password or API
-- key) is left out of backups.

CREATE TABLE printer_connections (
    printer_id  UUID PRIMARY KEY REFERENCES printers (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CONSTRAINT printer_connections_kind_ck CHECK (kind IN ('bambu', 'moonraker', 'prusalink')),
    host        TEXT NOT NULL CHECK (length(btrim(host)) > 0),
    serial      TEXT,
    username    TEXT,
    secret      TEXT,
    enabled     BOOLEAN NOT NULL DEFAULT true,
    -- The print it last saw start, and whether that one is logged, so a
    -- restart or reconnect never logs a print twice.
    job_key     TEXT,
    job_logged  BOOLEAN NOT NULL DEFAULT false,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Which spool sits in each of a printer's filament slots (for Bambu, the
-- AMS tray id: 0-15 for AMS units, 128-135 for AMS HT, 254-255 external).
CREATE TABLE printer_slots (
    printer_id  UUID NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    slot        SMALLINT NOT NULL CHECK (slot >= 0),
    spool_id    UUID NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    PRIMARY KEY (printer_id, slot)
);
CREATE INDEX printer_slots_spool_idx ON printer_slots (spool_id);

ALTER TABLE prints ADD COLUMN printer_id UUID REFERENCES printers (id) ON DELETE SET NULL;
