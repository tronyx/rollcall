-- A slicer preset can stand for a different filament in each color, such as
-- one "Bambu PLA Basic" preset used for every color. '' is any color, as for
-- a preset exported from Rollcall.
ALTER TABLE slicer_profiles
    ADD COLUMN color_hex VARCHAR(9) NOT NULL DEFAULT '',
    DROP INDEX slicer_profiles_owner_name_uq,
    ADD UNIQUE KEY slicer_profiles_owner_name_uq (owner_id, name, color_hex);
