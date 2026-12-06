-- Backups: a check after each one (it's opened and loaded into a throwaway
-- database), an optional password they're encrypted with, and one remote
-- place (S3-compatible storage) each is copied to.
ALTER TABLE app_settings ADD COLUMN backup_check_after BOOLEAN NOT NULL DEFAULT 1;
ALTER TABLE app_settings ADD COLUMN backup_password TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_enabled BOOLEAN NOT NULL DEFAULT 0;
ALTER TABLE app_settings ADD COLUMN backup_remote_endpoint TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_region TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_bucket TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_prefix TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_access_key TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_secret_key TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_path_style BOOLEAN NOT NULL DEFAULT 1;
-- The last copy that worked, and why copying has been failing since.
ALTER TABLE app_settings ADD COLUMN backup_remote_last_at TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_last_name TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_last_error TEXT;
ALTER TABLE app_settings ADD COLUMN backup_remote_last_error_at TEXT;

-- How the last check of each backup file went.
CREATE TABLE backup_checks (
    name       TEXT PRIMARY KEY,
    checked_at TEXT NOT NULL,
    ok         BOOLEAN NOT NULL,
    detail     TEXT
);
