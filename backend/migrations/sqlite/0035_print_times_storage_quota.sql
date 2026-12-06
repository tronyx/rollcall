-- When a print started and finished, apart from when its record was made.
-- `created_at` used to be moved to the moment a waiting slice was marked
-- printed; from now on it stays as it was and `finished_at` says when.
ALTER TABLE prints ADD COLUMN started_at TEXT;
ALTER TABLE prints ADD COLUMN finished_at TEXT;
-- Every print already printed finished when its record says. One a printer
-- reported has the time it ran, so it started that long before; for the
-- rest the start isn't known.
UPDATE prints SET finished_at = created_at WHERE NOT awaiting_print;
UPDATE prints
SET started_at = strftime('%Y-%m-%dT%H:%M:%f+00:00', created_at, '-' || duration_s || ' seconds')
WHERE NOT awaiting_print AND printer_id IS NOT NULL AND duration_s IS NOT NULL;

-- How much each account may keep in photos and uploaded model files, in
-- megabytes. Empty for no limit.
ALTER TABLE app_settings ADD COLUMN storage_quota_mb INTEGER CHECK (storage_quota_mb > 0);
