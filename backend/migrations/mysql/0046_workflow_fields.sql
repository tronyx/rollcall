-- The two amounts the quick-deduct buttons take, for each account.
ALTER TABLE user_settings ADD COLUMN quick_deduct_1_g DECIMAL(7,2) NOT NULL DEFAULT 10
    CHECK (quick_deduct_1_g > 0);
ALTER TABLE user_settings ADD COLUMN quick_deduct_2_g DECIMAL(7,2) NOT NULL DEFAULT 50
    CHECK (quick_deduct_2_g > 0);

-- A nozzle's diameter, a build plate's surface, and whether an item tied
-- to a printer is on it now or is a spare for it.
ALTER TABLE equipment ADD COLUMN nozzle_diameter_mm DECIMAL(4,2)
    CHECK (nozzle_diameter_mm IS NULL OR nozzle_diameter_mm > 0);
ALTER TABLE equipment ADD COLUMN plate_surface VARCHAR(80);
ALTER TABLE equipment ADD COLUMN installed BOOLEAN NOT NULL DEFAULT false;
