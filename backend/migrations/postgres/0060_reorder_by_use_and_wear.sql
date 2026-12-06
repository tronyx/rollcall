-- Reorder suggestions from use: how many days before a filament runs out,
-- at the pace it has been used, it goes on the list. 0 turns that off.
ALTER TABLE user_settings ADD COLUMN reorder_days_ahead INTEGER NOT NULL DEFAULT 14
    CHECK (reorder_days_ahead BETWEEN 0 AND 365);
-- The filaments that aren't suggested by use, because you don't buy them again.
CREATE TABLE reorder_skips (
    filament_id UUID PRIMARY KEY REFERENCES filaments (id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Wear: when an item went on a printer and came off again, so the prints
-- that printer logged in between count for it and for nothing else.
CREATE TABLE equipment_installs (
    id            UUID PRIMARY KEY DEFAULT uuidv7(),
    equipment_id  UUID NOT NULL REFERENCES equipment (id) ON DELETE CASCADE,
    printer_id    UUID NOT NULL REFERENCES printers (id) ON DELETE CASCADE,
    installed_at  TIMESTAMPTZ NOT NULL,
    removed_at    TIMESTAMPTZ,
    CONSTRAINT equipment_installs_order_ck CHECK (removed_at IS NULL OR removed_at >= installed_at)
);
CREATE INDEX equipment_installs_equipment_idx ON equipment_installs (equipment_id);
CREATE INDEX equipment_installs_printer_idx ON equipment_installs (printer_id);
-- What is on a printer now has been since it was added, as far as is known;
-- the date can be changed on the item.
INSERT INTO equipment_installs (id, equipment_id, printer_id, installed_at)
SELECT e.id, e.id, e.printer_id, e.created_at
FROM equipment e
WHERE e.installed AND e.printer_id IS NOT NULL;

-- Replace it after so many print hours, grams, or grams of abrasive
-- filament; empty for no limit. The counters count from `wear_reset_at`.
ALTER TABLE equipment ADD COLUMN replace_after_hours NUMERIC(8,1)
    CHECK (replace_after_hours IS NULL OR replace_after_hours > 0);
ALTER TABLE equipment ADD COLUMN replace_after_g NUMERIC(10,1)
    CHECK (replace_after_g IS NULL OR replace_after_g > 0);
ALTER TABLE equipment ADD COLUMN replace_after_abrasive_g NUMERIC(10,1)
    CHECK (replace_after_abrasive_g IS NULL OR replace_after_abrasive_g > 0);
ALTER TABLE equipment ADD COLUMN wear_reset_at TIMESTAMPTZ;
