-- OctoPrint joins the kinds of printer connection. MySQL and MariaDB name
-- and change a column's CHECK in different ways, so the table is rebuilt,
-- which reads the same on both; nothing refers to it.
--
-- `job_trays` is new: what was left on each AMS tray's spool when the
-- printer's current job started, as JSON. The percent used over the print
-- estimates its grams when the print's file can't be read. Like the job
-- itself, it's kept out of backups.
CREATE TABLE printer_connections_new (
    printer_id      BINARY(16) PRIMARY KEY,
    kind            VARCHAR(20) NOT NULL,
    host            VARCHAR(255) NOT NULL,
    serial          VARCHAR(100),
    username        VARCHAR(200),
    secret          TEXT,
    enabled         BOOLEAN NOT NULL DEFAULT true,
    job_key         VARCHAR(500),
    job_logged      BOOLEAN NOT NULL DEFAULT false,
    updated_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    job_started_at  DATETIME(6),
    job_trays       TEXT,
    CONSTRAINT printer_connections_kind_ck
        CHECK (kind IN ('bambu', 'moonraker', 'prusalink', 'octoprint')),
    CONSTRAINT printer_connections_host_ck CHECK (length(trim(host)) > 0),
    CONSTRAINT printer_connections_printer_fk2 FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
INSERT INTO printer_connections_new
    (printer_id, kind, host, serial, username, secret, enabled, job_key, job_logged, updated_at, job_started_at)
SELECT printer_id, kind, host, serial, username, secret, enabled, job_key, job_logged, updated_at, job_started_at
FROM printer_connections;
RENAME TABLE printer_connections TO printer_connections_old,
             printer_connections_new TO printer_connections;
DROP TABLE printer_connections_old;

-- For a print a printer reported: the printer's slot each filament came
-- from, what a person calls it ("AMS 2 · slot 3"), and the grams the
-- printer's own count suggests when the file's grams aren't known. The
-- estimate is only ever shown for a person to confirm.
ALTER TABLE print_slots ADD COLUMN printer_slot SMALLINT
    CHECK (printer_slot IS NULL OR printer_slot >= 0);
ALTER TABLE print_slots ADD COLUMN printer_slot_label VARCHAR(60);
ALTER TABLE print_slots ADD COLUMN estimated_grams DECIMAL(8,2)
    CHECK (estimated_grams IS NULL OR estimated_grams > 0);
