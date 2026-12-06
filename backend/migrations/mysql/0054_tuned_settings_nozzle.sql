-- Tuned settings can be for one nozzle size: a 0.6 mm nozzle wants other
-- speeds and flow than a 0.4. Empty goes for any size, as before, and
-- there is one row per filament, printer and size (kept by the app here,
-- as it is for filament and printer).
ALTER TABLE tuned_settings ADD COLUMN nozzle_diameter_mm DECIMAL(4,2)
    CHECK (nozzle_diameter_mm IS NULL OR (nozzle_diameter_mm > 0 AND nozzle_diameter_mm <= 10));
