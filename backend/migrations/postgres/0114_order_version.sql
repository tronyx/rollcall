-- Each change to an order moves its version on, so a save from a page
-- opened before the last change can be told apart and refused, instead
-- of putting back the status, tracking and items that page showed.
-- Backups leave it out: a restored order starts again at 1.
ALTER TABLE orders ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
