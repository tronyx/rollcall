-- A print from the slicer that hasn't been printed yet: it takes no filament
-- until a connected printer reports it, or you mark it printed.
ALTER TABLE prints ADD COLUMN awaiting_print BOOLEAN NOT NULL DEFAULT false;
