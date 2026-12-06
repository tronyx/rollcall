-- Migrations 0019 and 0024 changed column types with MODIFY, which on
-- MariaDB replaces the whole column definition: the CHECKs written next to
-- those columns went with it. And 0010 added spool_count without the range
-- PostgreSQL checks. This puts them back, as named table constraints that a
-- later MODIFY leaves alone. (MySQL keeps a column's CHECK through MODIFY,
-- so there these repeat rules it still has.)

-- Rows that break a rule can't be there when it is added. Rollcall checks
-- these values before it writes them, so such a row would have been written
-- around it. Each gets the nearest value that is allowed: a weight below
-- zero becomes zero, a spool that weighed nothing when full weighs what is
-- left on it (at least a gram), an unknown empty-spool weight is cleared.
-- `remaining_weight_g` is set first: MySQL reads it, new, for the next one.
UPDATE spools
SET remaining_weight_g = GREATEST(remaining_weight_g, 0),
    initial_weight_g = CASE WHEN initial_weight_g <= 0
                            THEN GREATEST(remaining_weight_g, 1)
                            ELSE initial_weight_g END
WHERE initial_weight_g <= 0 OR remaining_weight_g < 0;
UPDATE spools SET tare_weight_g = NULL WHERE tare_weight_g < 0;
UPDATE spools SET spool_count = LEAST(GREATEST(spool_count, 1), 999)
WHERE spool_count < 1 OR spool_count > 999;
UPDATE spool_weight_events SET weight_after_g = 0 WHERE weight_after_g < 0;
UPDATE spool_weight_events SET gross_reading_g = 0 WHERE gross_reading_g < 0;
-- Grams that aren't above zero: a slot still waiting, or skipped, goes back
-- to "not known yet", which the Prints page asks for. One already taken
-- from a spool keeps the smallest amount there is.
UPDATE print_slots SET grams = NULL WHERE grams <= 0 AND status <> 'logged';
UPDATE print_slots SET grams = 0.01 WHERE grams <= 0;

ALTER TABLE spools
    ADD CONSTRAINT spools_initial_weight_g_ck CHECK (initial_weight_g > 0),
    ADD CONSTRAINT spools_remaining_weight_g_ck CHECK (remaining_weight_g >= 0),
    ADD CONSTRAINT spools_tare_weight_g_ck CHECK (tare_weight_g >= 0),
    ADD CONSTRAINT spools_spool_count_ck CHECK (spool_count BETWEEN 1 AND 999);
ALTER TABLE spool_weight_events
    ADD CONSTRAINT spool_weight_events_weight_after_g_ck CHECK (weight_after_g >= 0),
    ADD CONSTRAINT spool_weight_events_gross_reading_g_ck CHECK (gross_reading_g >= 0);
ALTER TABLE print_slots
    ADD CONSTRAINT print_slots_grams_ck CHECK (grams > 0);

-- One default printer for each account. MySQL has no index that covers
-- only the default ones, so Rollcall keeps to it when it saves a printer.
-- Where two got through before, the older one stays the default.
UPDATE printers p
JOIN (SELECT owner_id, MIN(id) AS keep FROM printers
      WHERE is_default GROUP BY owner_id HAVING COUNT(*) > 1) d
  ON d.owner_id = p.owner_id
SET p.is_default = false
WHERE p.is_default AND p.id <> d.keep;

-- MySQL makes an index for each foreign key, but these two columns have
-- none, and a tag a printer reads is looked up among every spool the
-- printer's owner can change, so by the tag alone.
CREATE INDEX locations_parent_idx ON locations (parent_id);
CREATE INDEX models_parent_idx    ON models (parent_id);
CREATE INDEX spools_tag_idx       ON spools (printer_tag);
