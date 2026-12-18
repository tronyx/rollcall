-- A picture of a printer or a dryer. A photo now belongs to a spool, a
-- filament, a piece of equipment, a print, a printer or a dryer, and a
-- printer or dryer has at most one. As for the others, the app makes sure
-- exactly one is set.

ALTER TABLE photos
    ADD COLUMN printer_id BINARY(16) AFTER print_id,
    ADD COLUMN dryer_id BINARY(16) AFTER printer_id,
    ADD UNIQUE KEY photos_printer_uq (printer_id),
    ADD UNIQUE KEY photos_dryer_uq (dryer_id),
    ADD CONSTRAINT photos_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE,
    ADD CONSTRAINT photos_dryer_fk FOREIGN KEY (dryer_id) REFERENCES dryers (id) ON DELETE CASCADE;
