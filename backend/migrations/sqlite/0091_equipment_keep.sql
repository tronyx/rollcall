-- How many of an item to keep: fewer than this and it's running low, shown
-- on the Printers page and told as equipment_low. Null keeps no minimum.
ALTER TABLE equipment ADD COLUMN keep_at_least INTEGER
    CHECK (keep_at_least IS NULL OR keep_at_least >= 1);
