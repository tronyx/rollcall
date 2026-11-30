-- Keep at least this many spools of a filament: below it, it's time to
-- reorder. NULL means no minimum.
ALTER TABLE filaments ADD COLUMN reorder_below INTEGER;
