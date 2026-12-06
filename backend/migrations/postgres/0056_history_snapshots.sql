-- History that stays as it was. A print's filament keeps what it was and
-- what it cost at the moment it was taken, so deleting the spool or changing
-- its price later doesn't change past prints. The filament itself is kept
-- while it exists; the names are for when it is gone too.
ALTER TABLE print_slots ADD COLUMN filament_id UUID REFERENCES filaments (id) ON DELETE SET NULL;
ALTER TABLE print_slots ADD COLUMN brand_name TEXT;
ALTER TABLE print_slots ADD COLUMN material_code TEXT;
ALTER TABLE print_slots ADD COLUMN color_name TEXT;
ALTER TABLE print_slots ADD COLUMN spool_color_hex TEXT;
ALTER TABLE print_slots ADD COLUMN cost NUMERIC(14,6) CHECK (cost IS NULL OR cost >= 0);
ALTER TABLE print_slots ADD COLUMN currency VARCHAR(3);
CREATE INDEX print_slots_filament_idx ON print_slots (filament_id);

-- A print's electricity: the watts and the rate per kWh it was priced at,
-- the energy it took and what that cost.
ALTER TABLE prints ADD COLUMN power_w INTEGER CHECK (power_w IS NULL OR power_w > 0);
ALTER TABLE prints ADD COLUMN power_rate NUMERIC(12,6) CHECK (power_rate IS NULL OR power_rate >= 0);
ALTER TABLE prints ADD COLUMN power_wh NUMERIC(14,3) CHECK (power_wh IS NULL OR power_wh >= 0);
ALTER TABLE prints ADD COLUMN power_cost NUMERIC(14,6) CHECK (power_cost IS NULL OR power_cost >= 0);
ALTER TABLE prints ADD COLUMN power_currency VARCHAR(3);

-- Filament that left a spool some other way than a logged print: a weigh-in,
-- a quick deduct, "set remaining" or a scale. One row for each such change
-- in the weight history, with what the filament was and cost then. `grams`
-- is what left the spool; negative when a change put filament back (a
-- weigh-in that read more, an undo). `spool_id` and `weight_event_id` are
-- kept as plain values: the spool and its weight history can be deleted,
-- and these rows stay.
CREATE TABLE other_use (
    id              UUID PRIMARY KEY,
    owner_id        UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    spool_id        UUID NOT NULL,
    weight_event_id BIGINT NOT NULL,
    filament_id     UUID REFERENCES filaments (id) ON DELETE SET NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('quick_adjust', 'weigh_in', 'correction')),
    grams           NUMERIC(10,2) NOT NULL,
    cost            NUMERIC(14,6),
    currency        VARCHAR(3),
    brand_name      TEXT,
    material_code   TEXT,
    color_name      TEXT,
    color_hex       TEXT,
    created_at      TIMESTAMPTZ NOT NULL
);
-- A weight event is counted once. Its number alone could come round again
-- after a restore, so it is told apart together with its spool.
CREATE UNIQUE INDEX other_use_event_uq ON other_use (spool_id, weight_event_id);
CREATE INDEX other_use_owner_time_idx ON other_use (owner_id, created_at);
CREATE INDEX other_use_filament_idx ON other_use (filament_id);
