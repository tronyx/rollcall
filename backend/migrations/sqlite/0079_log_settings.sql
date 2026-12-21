-- Settings › Logging: how often a new log file starts (hourly, daily or
-- weekly) and how many are kept. Null uses LOG_ROTATION and LOG_KEEP.
ALTER TABLE app_settings ADD COLUMN log_rotation TEXT;
ALTER TABLE app_settings ADD COLUMN log_keep INTEGER;
