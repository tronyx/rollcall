-- A print a printer reported whose file it couldn't read is logged with the
-- slots it used and no grams yet: you enter them on the Prints page.
-- SQLite can't drop NOT NULL, so the table is rebuilt.

CREATE TABLE print_slots_new (
    print_id        BLOB NOT NULL REFERENCES prints (id) ON DELETE CASCADE,
    slot            INTEGER NOT NULL CHECK (slot >= 1),
    grams           NUMERIC CHECK (grams IS NULL OR grams > 0),
    profile_name    TEXT,
    filament_type   TEXT,
    color_hex       TEXT,
    status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'logged', 'skipped')),
    spool_id        BLOB REFERENCES spools (id) ON DELETE SET NULL,
    weight_event_id INTEGER REFERENCES spool_weight_events (id) ON DELETE SET NULL,
    PRIMARY KEY (print_id, slot)
);
INSERT INTO print_slots_new
    (print_id, slot, grams, profile_name, filament_type, color_hex, status, spool_id, weight_event_id)
SELECT print_id, slot, grams, profile_name, filament_type, color_hex, status, spool_id, weight_event_id
FROM print_slots;
DROP TABLE print_slots;
ALTER TABLE print_slots_new RENAME TO print_slots;
CREATE INDEX print_slots_pending_idx ON print_slots (print_id) WHERE status = 'pending';
