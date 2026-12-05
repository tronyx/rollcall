-- How many spools of the same filament one entry tracks. initial_weight_g
-- and remaining_weight_g are totals across all of them.

ALTER TABLE spools ADD COLUMN spool_count INTEGER NOT NULL DEFAULT 1 CHECK (spool_count BETWEEN 1 AND 999);
