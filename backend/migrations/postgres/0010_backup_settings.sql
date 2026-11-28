-- Automatic backups: on by default, once a day, keeping the last 7.
ALTER TABLE app_settings
    ADD COLUMN backup_enabled        BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN backup_interval_hours INTEGER NOT NULL DEFAULT 24
        CHECK (backup_interval_hours BETWEEN 1 AND 720),
    ADD COLUMN backup_keep           INTEGER NOT NULL DEFAULT 7
        CHECK (backup_keep BETWEEN 1 AND 365),
    ADD COLUMN last_backup_at        TIMESTAMPTZ;
