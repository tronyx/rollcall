-- A picture of a printer or a dryer. A photo now belongs to a spool, a
-- filament, a piece of equipment, a print, a printer or a dryer, and a
-- printer or dryer has at most one.

ALTER TABLE photos
    ADD COLUMN printer_id UUID REFERENCES printers (id) ON DELETE CASCADE,
    ADD COLUMN dryer_id UUID REFERENCES dryers (id) ON DELETE CASCADE;
ALTER TABLE photos DROP CONSTRAINT photos_one_owner_ck;
ALTER TABLE photos ADD CONSTRAINT photos_one_owner_ck
    CHECK (num_nonnulls(spool_id, filament_id, equipment_id, print_id, printer_id, dryer_id) = 1);
CREATE UNIQUE INDEX photos_printer_uq ON photos (printer_id) WHERE printer_id IS NOT NULL;
CREATE UNIQUE INDEX photos_dryer_uq ON photos (dryer_id) WHERE dryer_id IS NOT NULL;
