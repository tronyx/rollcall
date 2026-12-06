-- Reorder suggestions from use: how many days before a filament runs out,
-- at the pace it has been used, it goes on the list. 0 turns that off.
ALTER TABLE user_settings ADD COLUMN reorder_days_ahead INT NOT NULL DEFAULT 14
    CHECK (reorder_days_ahead BETWEEN 0 AND 365);
-- The filaments that aren't suggested by use, because you don't buy them again.
CREATE TABLE reorder_skips (
    filament_id BINARY(16) PRIMARY KEY,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT reorder_skips_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- Wear: when an item went on a printer and came off again, so the prints
-- that printer logged in between count for it and for nothing else.
CREATE TABLE equipment_installs (
    id            BINARY(16) PRIMARY KEY,
    equipment_id  BINARY(16) NOT NULL,
    printer_id    BINARY(16) NOT NULL,
    installed_at  DATETIME(6) NOT NULL,
    removed_at    DATETIME(6),
    CONSTRAINT equipment_installs_order_ck CHECK (removed_at IS NULL OR removed_at >= installed_at),
    KEY equipment_installs_equipment_idx (equipment_id),
    KEY equipment_installs_printer_idx (printer_id),
    CONSTRAINT equipment_installs_equipment_fk FOREIGN KEY (equipment_id) REFERENCES equipment (id) ON DELETE CASCADE,
    CONSTRAINT equipment_installs_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
-- What is on a printer now has been since it was added, as far as is known;
-- the date can be changed on the item.
INSERT INTO equipment_installs (id, equipment_id, printer_id, installed_at)
SELECT e.id, e.id, e.printer_id, e.created_at
FROM equipment e
WHERE e.installed AND e.printer_id IS NOT NULL;

-- Replace it after so many print hours, grams, or grams of abrasive
-- filament; empty for no limit. The counters count from `wear_reset_at`.
ALTER TABLE equipment ADD COLUMN replace_after_hours DECIMAL(8,1)
    CHECK (replace_after_hours IS NULL OR replace_after_hours > 0);
ALTER TABLE equipment ADD COLUMN replace_after_g DECIMAL(10,1)
    CHECK (replace_after_g IS NULL OR replace_after_g > 0);
ALTER TABLE equipment ADD COLUMN replace_after_abrasive_g DECIMAL(10,1)
    CHECK (replace_after_abrasive_g IS NULL OR replace_after_abrasive_g > 0);
ALTER TABLE equipment ADD COLUMN wear_reset_at DATETIME(6);
