-- Settings › Data kept: how many days of activity to keep, and how many
-- days of humidity readings to keep in full before they're thinned to one
-- a day. Null keeps everything.
ALTER TABLE app_settings ADD COLUMN activity_keep_days INTEGER;
ALTER TABLE app_settings ADD COLUMN humidity_full_days INTEGER;
