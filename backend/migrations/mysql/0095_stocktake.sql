-- Stocktake: when a spool was last seen where Rollcall says it is, by a
-- stocktake or a weigh-in. Null: never; it counts from when it was added.
-- Each statement stands alone, so a failure leaves nothing half done
-- (MySQL DDL isn't transactional).
ALTER TABLE spools ADD COLUMN last_checked_at DATETIME(6);

-- How many months a spool goes unchecked before it's flagged: 3, 6 or 12.
-- Null never flags one. Six for every account, new or not.
ALTER TABLE user_settings
    ADD COLUMN stocktake_flag_months INT DEFAULT 6,
    ADD CONSTRAINT user_settings_stocktake_flag_months_ck
        CHECK (stocktake_flag_months IS NULL OR stocktake_flag_months IN (3, 6, 12));
