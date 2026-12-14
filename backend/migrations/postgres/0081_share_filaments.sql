-- Whether a filament's page offers to share it with the Rollcall filament
-- database ("Share this filament", "Suggest a correction"), for each
-- account. On unless turned off in Settings.
ALTER TABLE user_settings ADD COLUMN share_filaments BOOLEAN NOT NULL DEFAULT true;
