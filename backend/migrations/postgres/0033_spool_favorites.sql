-- A spool you star, to find it quickly.
ALTER TABLE spools ADD COLUMN favorite BOOLEAN NOT NULL DEFAULT false;
