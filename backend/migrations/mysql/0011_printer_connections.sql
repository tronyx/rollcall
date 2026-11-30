-- Printer connections: Rollcall follows a printer over its own local API
-- (Bambu Lab over MQTT; Moonraker and PrusaLink to follow) and logs each
-- print by itself. A printer
-- has at most one connection. The secret (an access code, password or API
-- key) is left out of backups.

CREATE TABLE printer_connections (
    printer_id  BINARY(16) PRIMARY KEY,
    kind        VARCHAR(20) NOT NULL CHECK (kind IN ('bambu', 'moonraker', 'prusalink')),
    host        VARCHAR(255) NOT NULL CHECK (length(trim(host)) > 0),
    serial      VARCHAR(100),
    username    VARCHAR(200),
    secret      TEXT,
    enabled     BOOLEAN NOT NULL DEFAULT true,
    job_key     VARCHAR(500),
    job_logged  BOOLEAN NOT NULL DEFAULT false,
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT printer_connections_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE printer_slots (
    printer_id  BINARY(16) NOT NULL,
    slot        SMALLINT NOT NULL CHECK (slot >= 0),
    spool_id    BINARY(16) NOT NULL,
    PRIMARY KEY (printer_id, slot),
    KEY printer_slots_spool_idx (spool_id),
    CONSTRAINT printer_slots_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE,
    CONSTRAINT printer_slots_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

ALTER TABLE prints ADD COLUMN printer_id BINARY(16);
ALTER TABLE prints ADD CONSTRAINT prints_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE SET NULL;
