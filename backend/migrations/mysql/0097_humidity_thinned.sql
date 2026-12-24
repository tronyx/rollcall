-- How far the daily clean-up has thinned the humidity readings, so the next
-- one reads only what's new: every reading measured before
-- humidity_thinned_before is thinned, as of the run at humidity_thinned_at.
-- Null: it hasn't run, and the next one goes through them all.
ALTER TABLE app_settings
    ADD COLUMN humidity_thinned_before DATETIME(6) NULL,
    ADD COLUMN humidity_thinned_at DATETIME(6) NULL;
