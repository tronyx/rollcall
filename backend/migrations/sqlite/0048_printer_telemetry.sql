-- OctoPrint joins the kinds of printer connection. SQLite can't change a
-- CHECK, so the table is rebuilt; nothing refers to it.
--
-- `job_trays` is new: what was left on each AMS tray's spool when the
-- printer's current job started, as JSON. The percent used over the print
-- estimates its grams when the print's file can't be read. Like the job
-- itself, it's kept out of backups.
CREATE TABLE printer_connections_new (
    printer_id      BLOB PRIMARY KEY REFERENCES printers (id) ON DELETE CASCADE,
    kind            TEXT NOT NULL CHECK (kind IN ('bambu', 'moonraker', 'prusalink', 'octoprint')),
    host            TEXT NOT NULL CHECK (length(trim(host)) > 0),
    serial          TEXT,
    username        TEXT,
    secret          TEXT,
    enabled         BOOLEAN NOT NULL DEFAULT 1,
    job_key         TEXT,
    job_logged      BOOLEAN NOT NULL DEFAULT 0,
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    job_started_at  TEXT,
    job_trays       TEXT
);
INSERT INTO printer_connections_new
    (printer_id, kind, host, serial, username, secret, enabled, job_key, job_logged, updated_at, job_started_at)
SELECT printer_id, kind, host, serial, username, secret, enabled, job_key, job_logged, updated_at, job_started_at
FROM printer_connections;
DROP TABLE printer_connections;
ALTER TABLE printer_connections_new RENAME TO printer_connections;

-- For a print a printer reported: the printer's slot each filament came
-- from, what a person calls it ("AMS 2 · slot 3"), and the grams the
-- printer's own count suggests when the file's grams aren't known. The
-- estimate is only ever shown for a person to confirm.
ALTER TABLE print_slots ADD COLUMN printer_slot INTEGER
    CHECK (printer_slot IS NULL OR printer_slot >= 0);
ALTER TABLE print_slots ADD COLUMN printer_slot_label TEXT;
ALTER TABLE print_slots ADD COLUMN estimated_grams NUMERIC
    CHECK (estimated_grams IS NULL OR estimated_grams > 0);
