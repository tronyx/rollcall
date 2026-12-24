-- Stocktake: when a spool was last seen where Rollcall says it is, by a
-- stocktake or a weigh-in. Null: never; it counts from when it was added.
ALTER TABLE spools ADD COLUMN last_checked_at TIMESTAMPTZ;

-- How many months a spool goes unchecked before it's flagged: 3, 6 or 12.
-- Null never flags one. Six for every account, new or not.
ALTER TABLE user_settings ADD COLUMN stocktake_flag_months INTEGER DEFAULT 6
    CHECK (stocktake_flag_months IS NULL OR stocktake_flag_months IN (3, 6, 12));
