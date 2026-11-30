-- Filament know-how: material defaults that new filaments start from,
-- how long an open spool of a material stays dry, abrasive filaments, and
-- printers with a hardened nozzle.

ALTER TABLE materials ADD COLUMN default_nozzle_temp_min_c INTEGER CHECK (default_nozzle_temp_min_c BETWEEN 150 AND 500);
ALTER TABLE materials ADD COLUMN default_nozzle_temp_max_c INTEGER CHECK (default_nozzle_temp_max_c BETWEEN 150 AND 500);
ALTER TABLE materials ADD COLUMN default_bed_temp_min_c INTEGER CHECK (default_bed_temp_min_c BETWEEN 0 AND 150);
ALTER TABLE materials ADD COLUMN default_bed_temp_max_c INTEGER CHECK (default_bed_temp_max_c BETWEEN 0 AND 150);
-- Days an opened spool stays dry enough; NULL: it doesn't need drying.
ALTER TABLE materials ADD COLUMN dry_after_days INTEGER CHECK (dry_after_days > 0);
-- NULL: as its material is.
ALTER TABLE filaments ADD COLUMN is_abrasive BOOLEAN;
ALTER TABLE printers ADD COLUMN hardened_nozzle BOOLEAN NOT NULL DEFAULT 0;

UPDATE materials SET default_nozzle_temp_min_c = 190, default_nozzle_temp_max_c = 230, default_bed_temp_min_c = 45, default_bed_temp_max_c = 65, dry_after_days = 60 WHERE family = 'PLA';
UPDATE materials SET default_nozzle_temp_min_c = 220, default_nozzle_temp_max_c = 250, default_bed_temp_min_c = 70, default_bed_temp_max_c = 85, dry_after_days = 30 WHERE family = 'PETG';
UPDATE materials SET default_nozzle_temp_min_c = 230, default_nozzle_temp_max_c = 260, default_bed_temp_min_c = 90, default_bed_temp_max_c = 110, dry_after_days = 30 WHERE family = 'ABS';
UPDATE materials SET default_nozzle_temp_min_c = 235, default_nozzle_temp_max_c = 265, default_bed_temp_min_c = 90, default_bed_temp_max_c = 110, dry_after_days = 30 WHERE family = 'ASA';
UPDATE materials SET default_nozzle_temp_min_c = 210, default_nozzle_temp_max_c = 240, default_bed_temp_min_c = 30, default_bed_temp_max_c = 60, dry_after_days = 7 WHERE family = 'TPU';
UPDATE materials SET default_nozzle_temp_min_c = 250, default_nozzle_temp_max_c = 290, default_bed_temp_min_c = 70, default_bed_temp_max_c = 100, dry_after_days = 3 WHERE family = 'PA';
UPDATE materials SET default_nozzle_temp_min_c = 260, default_nozzle_temp_max_c = 300, default_bed_temp_min_c = 100, default_bed_temp_max_c = 120, dry_after_days = 7 WHERE family = 'PC';
UPDATE materials SET default_nozzle_temp_min_c = 220, default_nozzle_temp_max_c = 250, default_bed_temp_min_c = 90, default_bed_temp_max_c = 110, dry_after_days = 30 WHERE family = 'HIPS';
UPDATE materials SET default_nozzle_temp_min_c = 190, default_nozzle_temp_max_c = 220, default_bed_temp_min_c = 45, default_bed_temp_max_c = 60, dry_after_days = 2 WHERE family = 'PVA';
