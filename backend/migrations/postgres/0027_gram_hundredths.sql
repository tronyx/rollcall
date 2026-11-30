-- Slicers show grams to two decimals, so spool weights and their history
-- keep hundredths of a gram, like a print's grams already do.
ALTER TABLE spools
    ALTER COLUMN initial_weight_g TYPE NUMERIC(9,2),
    ALTER COLUMN remaining_weight_g TYPE NUMERIC(9,2),
    ALTER COLUMN tare_weight_g TYPE NUMERIC(9,2);
ALTER TABLE spool_weight_events
    ALTER COLUMN delta_g TYPE NUMERIC(9,2),
    ALTER COLUMN weight_after_g TYPE NUMERIC(9,2),
    ALTER COLUMN gross_reading_g TYPE NUMERIC(9,2);
