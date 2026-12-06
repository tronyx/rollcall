-- History that stays as it was. A print's filament keeps what it was and
-- what it cost at the moment it was taken, so deleting the spool or changing
-- its price later doesn't change past prints. The filament itself is kept
-- while it exists; the names are for when it is gone too.
ALTER TABLE print_slots ADD COLUMN filament_id BINARY(16);
ALTER TABLE print_slots ADD COLUMN brand_name VARCHAR(200);
ALTER TABLE print_slots ADD COLUMN material_code VARCHAR(100);
ALTER TABLE print_slots ADD COLUMN color_name VARCHAR(200);
ALTER TABLE print_slots ADD COLUMN spool_color_hex VARCHAR(20);
ALTER TABLE print_slots ADD COLUMN cost DECIMAL(14,6) CHECK (cost IS NULL OR cost >= 0);
ALTER TABLE print_slots ADD COLUMN currency VARCHAR(3);
ALTER TABLE print_slots ADD CONSTRAINT print_slots_filament_fk
    FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE SET NULL;

-- A print's electricity: the watts and the rate per kWh it was priced at,
-- the energy it took and what that cost.
ALTER TABLE prints ADD COLUMN power_w INTEGER CHECK (power_w IS NULL OR power_w > 0);
ALTER TABLE prints ADD COLUMN power_rate DECIMAL(12,6) CHECK (power_rate IS NULL OR power_rate >= 0);
ALTER TABLE prints ADD COLUMN power_wh DECIMAL(14,3) CHECK (power_wh IS NULL OR power_wh >= 0);
ALTER TABLE prints ADD COLUMN power_cost DECIMAL(14,6) CHECK (power_cost IS NULL OR power_cost >= 0);
ALTER TABLE prints ADD COLUMN power_currency VARCHAR(3);

-- Filament that left a spool some other way than a logged print: a weigh-in,
-- a quick deduct, "set remaining" or a scale. One row for each such change
-- in the weight history, with what the filament was and cost then. `grams`
-- is what left the spool; negative when a change put filament back (a
-- weigh-in that read more, an undo). `spool_id` and `weight_event_id` are
-- kept as plain values: the spool and its weight history can be deleted,
-- and these rows stay.
CREATE TABLE other_use (
    id              BINARY(16) PRIMARY KEY,
    owner_id        BINARY(16) NOT NULL,
    spool_id        BINARY(16) NOT NULL,
    weight_event_id BIGINT NOT NULL,
    filament_id     BINARY(16),
    kind            VARCHAR(20) NOT NULL CHECK (kind IN ('quick_adjust', 'weigh_in', 'correction')),
    grams           DECIMAL(10,2) NOT NULL,
    cost            DECIMAL(14,6),
    currency        VARCHAR(3),
    brand_name      VARCHAR(200),
    material_code   VARCHAR(100),
    color_name      VARCHAR(200),
    color_hex       VARCHAR(20),
    created_at      DATETIME(6) NOT NULL,
    -- A weight event is counted once. Its number alone could come round again
    -- after a restore, so it is told apart together with its spool.
    UNIQUE KEY other_use_event_uq (spool_id, weight_event_id),
    KEY other_use_owner_time_idx (owner_id, created_at),
    CONSTRAINT other_use_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT other_use_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
