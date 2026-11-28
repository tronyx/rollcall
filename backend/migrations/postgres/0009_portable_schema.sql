-- Rollcall also runs on SQLite and MySQL/MariaDB now, with the same queries
-- on all three. This brings the PostgreSQL schema in line with the others;
-- no data changes.
--
-- - Enum columns become TEXT with a CHECK listing the allowed values.
-- - The app sets updated_at itself, so the triggers that did go.
-- - spool_access() and adopt_unowned() moved into the app.

-- Constraints and partial indexes that compare an enum column to a literal
-- are dropped first and recreated afterwards.
ALTER TABLE spools DROP CONSTRAINT spools_emptied_consistent_ck;
ALTER TABLE spool_weight_events DROP CONSTRAINT weight_events_weigh_in_has_reading_ck;
DROP INDEX spools_in_stock_remaining_idx;
DROP INDEX print_slots_pending_idx;

ALTER TABLE spools
    ALTER COLUMN status DROP DEFAULT,
    ALTER COLUMN status TYPE TEXT USING status::text,
    ALTER COLUMN status SET DEFAULT 'sealed',
    ADD CONSTRAINT spools_status_ck
        CHECK (status IN ('sealed', 'active', 'drying', 'empty', 'archived')),
    ALTER COLUMN acquisition DROP DEFAULT,
    ALTER COLUMN acquisition TYPE TEXT USING acquisition::text,
    ALTER COLUMN acquisition SET DEFAULT 'bought',
    ADD CONSTRAINT spools_acquisition_ck CHECK (acquisition IN ('bought', 'gift', 'other')),
    ADD CONSTRAINT spools_emptied_consistent_ck CHECK (status <> 'empty' OR emptied_at IS NOT NULL);

ALTER TABLE spool_weight_events
    ALTER COLUMN kind TYPE TEXT USING kind::text,
    ADD CONSTRAINT spool_weight_events_kind_ck
        CHECK (kind IN ('initial', 'print', 'quick_adjust', 'weigh_in', 'correction')),
    ADD CONSTRAINT weight_events_weigh_in_has_reading_ck
        CHECK (kind <> 'weigh_in' OR gross_reading_g IS NOT NULL);

ALTER TABLE locations
    ALTER COLUMN kind DROP DEFAULT,
    ALTER COLUMN kind TYPE TEXT USING kind::text,
    ALTER COLUMN kind SET DEFAULT 'other',
    ADD CONSTRAINT locations_kind_ck
        CHECK (kind IN ('dry_box', 'ams_slot', 'printer', 'dryer', 'shelf', 'other'));

ALTER TABLE filaments
    ALTER COLUMN spec_source DROP DEFAULT,
    ALTER COLUMN spec_source TYPE TEXT USING spec_source::text,
    ALTER COLUMN spec_source SET DEFAULT 'manual',
    ADD CONSTRAINT filaments_spec_source_ck CHECK (spec_source IN ('manual', 'scraped', 'llm'));

ALTER TABLE equipment
    ALTER COLUMN category TYPE TEXT USING category::text,
    ADD CONSTRAINT equipment_category_ck CHECK (category IN ('equipment', 'accessory')),
    ALTER COLUMN acquisition DROP DEFAULT,
    ALTER COLUMN acquisition TYPE TEXT USING acquisition::text,
    ALTER COLUMN acquisition SET DEFAULT 'bought',
    ADD CONSTRAINT equipment_acquisition_ck CHECK (acquisition IN ('bought', 'gift', 'other'));

ALTER TABLE print_slots
    ALTER COLUMN status DROP DEFAULT,
    ALTER COLUMN status TYPE TEXT USING status::text,
    ALTER COLUMN status SET DEFAULT 'pending',
    ADD CONSTRAINT print_slots_status_ck CHECK (status IN ('pending', 'logged', 'skipped'));

ALTER TABLE location_shares
    ALTER COLUMN access DROP DEFAULT,
    ALTER COLUMN access TYPE TEXT USING access::text,
    ALTER COLUMN access SET DEFAULT 'view',
    ADD CONSTRAINT location_shares_access_ck CHECK (access IN ('view', 'edit'));

CREATE INDEX spools_in_stock_remaining_idx ON spools (remaining_weight_g)
    WHERE status NOT IN ('empty', 'archived');
CREATE INDEX print_slots_pending_idx ON print_slots (print_id) WHERE status = 'pending';

DROP TYPE spool_status;
DROP TYPE weight_event_kind;
DROP TYPE location_kind;
DROP TYPE spec_source;
DROP TYPE acquisition_kind;
DROP TYPE equipment_category;
DROP TYPE print_slot_status;
DROP TYPE share_access;

DROP FUNCTION spool_access(UUID, UUID, UUID);
DROP FUNCTION adopt_unowned(UUID);

DROP TRIGGER brands_set_updated_at ON brands;
DROP TRIGGER materials_set_updated_at ON materials;
DROP TRIGGER locations_set_updated_at ON locations;
DROP TRIGGER printers_set_updated_at ON printers;
DROP TRIGGER filaments_set_updated_at ON filaments;
DROP TRIGGER tuned_settings_set_updated_at ON tuned_settings;
DROP TRIGGER spools_set_updated_at ON spools;
DROP TRIGGER app_settings_set_updated_at ON app_settings;
DROP TRIGGER equipment_set_updated_at ON equipment;
DROP TRIGGER users_set_updated_at ON users;
DROP TRIGGER user_settings_set_updated_at ON user_settings;
DROP FUNCTION set_updated_at();
