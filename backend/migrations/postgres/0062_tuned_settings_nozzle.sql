-- Tuned settings can be for one nozzle size: a 0.6 mm nozzle wants other
-- speeds and flow than a 0.4. Empty goes for any size, as before, and
-- there is one row per filament, printer and size.
ALTER TABLE tuned_settings ADD COLUMN nozzle_diameter_mm NUMERIC(4,2)
    CHECK (nozzle_diameter_mm IS NULL OR (nozzle_diameter_mm > 0 AND nozzle_diameter_mm <= 10));
ALTER TABLE tuned_settings DROP CONSTRAINT tuned_settings_filament_printer_uq;
ALTER TABLE tuned_settings ADD CONSTRAINT tuned_settings_filament_printer_nozzle_uq
    UNIQUE NULLS NOT DISTINCT (filament_id, printer_id, nozzle_diameter_mm);
