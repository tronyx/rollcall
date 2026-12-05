-- Indexes for the columns other tables are looked up by. PostgreSQL makes
-- none for a foreign key by itself, so deleting a spool, a printer or a
-- weight entry read every print slot to clear its reference, and finding a
-- spool's prints or the locations inside one read the whole table.
CREATE INDEX print_slots_spool_idx ON print_slots (spool_id);
CREATE INDEX print_slots_event_idx ON print_slots (weight_event_id);
CREATE INDEX prints_printer_idx    ON prints (printer_id);
CREATE INDEX activity_print_idx    ON activity (print_id);
CREATE INDEX locations_parent_idx  ON locations (parent_id);
CREATE INDEX models_parent_idx     ON models (parent_id);
-- A tag a printer reads is looked up among every spool the printer's owner
-- can change, not only their own, so by the tag alone.
CREATE INDEX spools_tag_idx        ON spools (printer_tag);

-- Searches compare lower(column) with LIKE, which the trigram indexes on
-- the columns as written could never serve. These are on what is compared.
DROP INDEX IF EXISTS brands_name_trgm_idx;
DROP INDEX IF EXISTS filaments_color_trgm_idx;
DROP INDEX IF EXISTS filaments_product_trgm_idx;
CREATE INDEX brands_name_trgm_idx ON brands USING gin (lower(name) gin_trgm_ops);
CREATE INDEX filaments_color_trgm_idx ON filaments USING gin (lower(color_name) gin_trgm_ops);
CREATE INDEX filaments_product_trgm_idx ON filaments
    USING gin (lower(coalesce(product_name, '')) gin_trgm_ops);
