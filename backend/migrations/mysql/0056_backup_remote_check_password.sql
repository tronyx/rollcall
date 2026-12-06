-- Backups: a check after each one (it's opened and loaded into a throwaway
-- database), an optional password they're encrypted with, and one remote
-- place (S3-compatible storage) each is copied to.
ALTER TABLE app_settings
    ADD COLUMN backup_check_after BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN backup_password TEXT,
    ADD COLUMN backup_remote_enabled BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN backup_remote_endpoint TEXT,
    ADD COLUMN backup_remote_region TEXT,
    ADD COLUMN backup_remote_bucket TEXT,
    ADD COLUMN backup_remote_prefix TEXT,
    ADD COLUMN backup_remote_access_key TEXT,
    ADD COLUMN backup_remote_secret_key TEXT,
    ADD COLUMN backup_remote_path_style BOOLEAN NOT NULL DEFAULT true,
    -- The last copy that worked, and why copying has been failing since.
    ADD COLUMN backup_remote_last_at DATETIME(6),
    ADD COLUMN backup_remote_last_name TEXT,
    ADD COLUMN backup_remote_last_error TEXT,
    ADD COLUMN backup_remote_last_error_at DATETIME(6);

-- How the last check of each backup file went.
CREATE TABLE backup_checks (
    name       VARCHAR(190) PRIMARY KEY,
    checked_at DATETIME(6) NOT NULL,
    ok         BOOLEAN NOT NULL,
    detail     TEXT
) DEFAULT CHARSET = utf8mb4;
