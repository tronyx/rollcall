-- The RFID tag a printer reads on a spool (a Bambu Lab spool's tray UUID),
-- remembered so the spool goes into the right slot by itself next time.
ALTER TABLE spools ADD COLUMN printer_tag VARCHAR(64);
CREATE INDEX spools_printer_tag_idx ON spools (owner_id, printer_tag);
