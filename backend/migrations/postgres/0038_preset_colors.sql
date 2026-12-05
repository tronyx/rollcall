-- A slicer preset can stand for a different filament in each color, such as
-- one "Bambu PLA Basic" preset used for every color. '' is any color, as for
-- a preset exported from Rollcall.
ALTER TABLE slicer_profiles ADD COLUMN color_hex TEXT NOT NULL DEFAULT '';
DROP INDEX IF EXISTS slicer_profiles_owner_name_uq;
CREATE UNIQUE INDEX slicer_profiles_owner_name_uq ON slicer_profiles (owner_id, name, color_hex);
