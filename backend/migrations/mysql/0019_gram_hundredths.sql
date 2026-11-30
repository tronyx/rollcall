-- Slicers show grams to two decimals, so spool weights and their history
-- keep hundredths of a gram, like a print's grams already do.
ALTER TABLE spools
    MODIFY initial_weight_g DECIMAL(9,2) NOT NULL,
    MODIFY remaining_weight_g DECIMAL(9,2) NOT NULL,
    MODIFY tare_weight_g DECIMAL(9,2);
ALTER TABLE spool_weight_events
    MODIFY delta_g DECIMAL(9,2) NOT NULL,
    MODIFY weight_after_g DECIMAL(9,2) NOT NULL,
    MODIFY gross_reading_g DECIMAL(9,2);
