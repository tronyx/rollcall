-- A nozzle item says whether it's hardened (NULL: not a nozzle, or not said).
-- Installed on a printer, it sets the printer's own nozzle fields.
ALTER TABLE equipment ADD COLUMN nozzle_hardened BOOLEAN;
