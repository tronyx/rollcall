-- OctoPrint joins the kinds of printer connection.
ALTER TABLE printer_connections DROP CONSTRAINT printer_connections_kind_ck;
ALTER TABLE printer_connections ADD CONSTRAINT printer_connections_kind_ck
    CHECK (kind IN ('bambu', 'moonraker', 'prusalink', 'octoprint'));

-- What was left on each AMS tray's spool when the printer's current job
-- started, as JSON: the percent used over the print estimates its grams
-- when the print's file can't be read. Like the job itself, it's kept out
-- of backups.
ALTER TABLE printer_connections ADD COLUMN job_trays TEXT;

-- For a print a printer reported: the printer's slot each filament came
-- from, what a person calls it ("AMS 2 · slot 3"), and the grams the
-- printer's own count suggests when the file's grams aren't known. The
-- estimate is only ever shown for a person to confirm.
ALTER TABLE print_slots ADD COLUMN printer_slot SMALLINT
    CHECK (printer_slot IS NULL OR printer_slot >= 0);
ALTER TABLE print_slots ADD COLUMN printer_slot_label TEXT;
ALTER TABLE print_slots ADD COLUMN estimated_grams NUMERIC(8,2)
    CHECK (estimated_grams IS NULL OR estimated_grams > 0);
