-- Whether a spool is a refill: filament sold without a spool of its own,
-- to wind onto a reusable one.

ALTER TABLE spools ADD COLUMN is_refill BOOLEAN NOT NULL DEFAULT false;
