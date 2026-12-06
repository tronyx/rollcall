-- Indexes for the columns other tables are looked up by. SQLite makes none
-- for a foreign key by itself, so deleting a spool, a printer or a weight
-- entry read every print slot to clear its reference, and finding a spool's
-- prints or the locations inside one read the whole table.
CREATE INDEX print_slots_spool_idx ON print_slots (spool_id);
CREATE INDEX print_slots_event_idx ON print_slots (weight_event_id);
CREATE INDEX prints_printer_idx    ON prints (printer_id);
CREATE INDEX activity_print_idx    ON activity (print_id);
CREATE INDEX locations_parent_idx  ON locations (parent_id);
CREATE INDEX models_parent_idx     ON models (parent_id);
-- A tag a printer reads is looked up among every spool the printer's owner
-- can change, not only their own, so by the tag alone.
CREATE INDEX spools_tag_idx        ON spools (printer_tag);
