-- =============================================================================
-- Rollcall on SQLite: the whole schema, matching PostgreSQL migrations 0001-0009.
--
-- SQLite has no UUID, timestamp or decimal types, so:
--   ids are 16-byte BLOBs; times are TEXT (RFC 3339, UTC) and dates TEXT
--   (YYYY-MM-DD), both written by the app; NUMERIC columns hold the numbers.
-- Regular-expression checks are written with GLOB.
-- =============================================================================

-- A timestamp default in the format the app writes.
-- (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))

CREATE TABLE users (
    id              BLOB PRIMARY KEY,
    username        TEXT NOT NULL CHECK (length(username) BETWEEN 1 AND 40
                                         AND username NOT GLOB '*[^A-Za-z0-9._-]*'),
    password_hash   TEXT NOT NULL,
    is_admin        BOOLEAN NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX users_username_key ON users (lower(username));

CREATE TABLE sessions (
    token_hash      BLOB PRIMARY KEY,
    user_id         BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    expires_at      TEXT NOT NULL
);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);

CREATE TABLE api_tokens (
    id              BLOB PRIMARY KEY,
    user_id         BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name            TEXT NOT NULL CHECK (trim(name) <> ''),
    token_hash      BLOB NOT NULL UNIQUE,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    last_used_at    TEXT
);
CREATE INDEX api_tokens_user_id_idx ON api_tokens (user_id);

-- -----------------------------------------------------------------------------
-- Shared lists
-- -----------------------------------------------------------------------------

CREATE TABLE brands (
    id          BLOB PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    website     TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX brands_name_ci_uq ON brands (lower(name));

CREATE TABLE materials (
    id              BLOB PRIMARY KEY,
    code            TEXT NOT NULL CHECK (code GLOB '[A-Z0-9]*' AND code NOT GLOB '*[^A-Z0-9+-]*'),
    display_name    TEXT NOT NULL,
    family          TEXT NOT NULL,
    density_g_cm3   NUMERIC CHECK (density_g_cm3 > 0),
    default_drying_temp_c     INTEGER CHECK (default_drying_temp_c BETWEEN 30 AND 150),
    default_drying_time_min   INTEGER CHECK (default_drying_time_min > 0),
    is_abrasive     BOOLEAN NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX materials_code_uq ON materials (code);
CREATE INDEX materials_family_idx ON materials (family);

INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive) VALUES
    (randomblob(16), 'PLA',      'PLA',                    'PLA',   1.24, 50, 480, 0),
    (randomblob(16), 'PLA+',     'PLA+ / Tough PLA',       'PLA',   1.23, 50, 480, 0),
    (randomblob(16), 'PLA-SILK', 'Silk PLA',               'PLA',   1.24, 50, 480, 0),
    (randomblob(16), 'PLA-MATTE','Matte PLA',              'PLA',   1.30, 50, 480, 0),
    (randomblob(16), 'PLA-CF',   'PLA Carbon Fiber',       'PLA',   1.30, 55, 480, 1),
    (randomblob(16), 'PETG',     'PETG',                   'PETG',  1.27, 65, 480, 0),
    (randomblob(16), 'PETG-CF',  'PETG Carbon Fiber',      'PETG',  1.30, 65, 480, 1),
    (randomblob(16), 'ABS',      'ABS',                    'ABS',   1.04, 80, 480, 0),
    (randomblob(16), 'ASA',      'ASA',                    'ASA',   1.07, 80, 480, 0),
    (randomblob(16), 'TPU',      'TPU',                    'TPU',   1.21, 55, 480, 0),
    (randomblob(16), 'PA',       'Nylon (PA)',             'PA',    1.14, 80, 720, 0),
    (randomblob(16), 'PA-CF',    'Nylon Carbon Fiber',     'PA',    1.20, 80, 720, 1),
    (randomblob(16), 'PC',       'Polycarbonate',          'PC',    1.20, 80, 480, 0),
    (randomblob(16), 'HIPS',     'HIPS',                   'HIPS',  1.04, 60, 240, 0),
    (randomblob(16), 'PVA',      'PVA (support)',          'PVA',   1.23, 55, 480, 0);

-- Defaults for new accounts, and switches for the whole install. One row.
CREATE TABLE app_settings (
    id                      INTEGER PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    low_stock_threshold_g   NUMERIC NOT NULL DEFAULT 200 CHECK (low_stock_threshold_g >= 0),
    default_currency        TEXT NOT NULL DEFAULT 'USD'
                            CHECK (length(default_currency) = 3
                                   AND default_currency NOT GLOB '*[^A-Z]*'),
    registration_enabled    BOOLEAN NOT NULL DEFAULT 0,
    updated_at              TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
INSERT INTO app_settings DEFAULT VALUES;

CREATE TABLE user_settings (
    user_id                 BLOB PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    low_stock_threshold_g   NUMERIC NOT NULL DEFAULT 200 CHECK (low_stock_threshold_g >= 0),
    default_currency        TEXT NOT NULL DEFAULT 'USD'
                            CHECK (length(default_currency) = 3
                                   AND default_currency NOT GLOB '*[^A-Z]*'),
    updated_at              TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);

-- -----------------------------------------------------------------------------
-- Each account's inventory
-- -----------------------------------------------------------------------------

CREATE TABLE locations (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    kind        TEXT NOT NULL DEFAULT 'other'
                CHECK (kind IN ('dry_box', 'ams_slot', 'printer', 'dryer', 'shelf', 'other')),
    description TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX locations_name_ci_uq ON locations (owner_id, lower(name));
CREATE INDEX locations_owner_idx ON locations (owner_id);

CREATE TABLE location_shares (
    location_id BLOB NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    user_id     BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    access      TEXT NOT NULL DEFAULT 'view' CHECK (access IN ('view', 'edit')),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (location_id, user_id)
);
CREATE INDEX location_shares_user_idx ON location_shares (user_id);

CREATE TABLE printers (
    id                  BLOB PRIMARY KEY,
    owner_id            BLOB REFERENCES users (id) ON DELETE CASCADE,
    name                TEXT NOT NULL CHECK (length(trim(name)) > 0),
    model               TEXT,
    nozzle_diameter_mm  NUMERIC NOT NULL DEFAULT 0.40 CHECK (nozzle_diameter_mm > 0),
    is_default          BOOLEAN NOT NULL DEFAULT 0,
    notes               TEXT,
    created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX printers_name_ci_uq ON printers (owner_id, lower(name));
CREATE UNIQUE INDEX printers_one_default_uq ON printers (owner_id) WHERE is_default;
CREATE INDEX printers_owner_idx ON printers (owner_id);

CREATE TABLE filaments (
    id                  BLOB PRIMARY KEY,
    owner_id            BLOB REFERENCES users (id) ON DELETE CASCADE,
    brand_id            BLOB NOT NULL REFERENCES brands (id) ON DELETE RESTRICT,
    material_id         BLOB NOT NULL REFERENCES materials (id) ON DELETE RESTRICT,
    product_name        TEXT,
    color_name          TEXT NOT NULL CHECK (length(trim(color_name)) > 0),
    color_hex           TEXT CHECK (color_hex GLOB '#[0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f]'),
    color_hex_secondary TEXT CHECK (color_hex_secondary GLOB '#[0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f]'),
    diameter_mm         NUMERIC NOT NULL DEFAULT 1.75 CHECK (diameter_mm IN (1.75, 2.85, 3.00)),
    nominal_weight_g    NUMERIC CHECK (nominal_weight_g > 0),
    typical_tare_g      NUMERIC CHECK (typical_tare_g >= 0),
    nozzle_temp_min_c   INTEGER CHECK (nozzle_temp_min_c BETWEEN 150 AND 500),
    nozzle_temp_max_c   INTEGER CHECK (nozzle_temp_max_c BETWEEN 150 AND 500),
    bed_temp_min_c      INTEGER CHECK (bed_temp_min_c BETWEEN 0 AND 150),
    bed_temp_max_c      INTEGER CHECK (bed_temp_max_c BETWEEN 0 AND 150),
    print_speed_min_mm_s INTEGER CHECK (print_speed_min_mm_s > 0),
    print_speed_max_mm_s INTEGER CHECK (print_speed_max_mm_s > 0),
    drying_temp_c       INTEGER CHECK (drying_temp_c BETWEEN 30 AND 150),
    drying_time_min     INTEGER CHECK (drying_time_min > 0),
    density_g_cm3       NUMERIC CHECK (density_g_cm3 > 0),
    td_value            NUMERIC CHECK (td_value > 0 AND td_value <= 100),
    source_url          TEXT,
    image_url           TEXT,
    spec_source         TEXT NOT NULL DEFAULT 'manual' CHECK (spec_source IN ('manual', 'scraped', 'llm')),
    scraped_at          TEXT,
    scrape_raw          TEXT,
    created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT filaments_nozzle_range_ck CHECK (nozzle_temp_min_c IS NULL OR nozzle_temp_max_c IS NULL OR nozzle_temp_min_c <= nozzle_temp_max_c),
    CONSTRAINT filaments_bed_range_ck    CHECK (bed_temp_min_c    IS NULL OR bed_temp_max_c    IS NULL OR bed_temp_min_c    <= bed_temp_max_c),
    CONSTRAINT filaments_speed_range_ck  CHECK (print_speed_min_mm_s IS NULL OR print_speed_max_mm_s IS NULL OR print_speed_min_mm_s <= print_speed_max_mm_s)
);
CREATE INDEX filaments_brand_idx    ON filaments (brand_id);
CREATE INDEX filaments_material_idx ON filaments (material_id);
CREATE INDEX filaments_owner_idx    ON filaments (owner_id);
CREATE UNIQUE INDEX filaments_source_url_uq ON filaments (owner_id, source_url)
    WHERE source_url IS NOT NULL;
CREATE UNIQUE INDEX filaments_identity_uq ON filaments
    (owner_id, brand_id, material_id, lower(coalesce(product_name, '')), lower(color_name), diameter_mm);

CREATE TABLE tuned_settings (
    id                  BLOB PRIMARY KEY,
    filament_id         BLOB NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    printer_id          BLOB REFERENCES printers (id) ON DELETE CASCADE,
    nozzle_temp_c       INTEGER CHECK (nozzle_temp_c BETWEEN 150 AND 500),
    first_layer_nozzle_temp_c INTEGER CHECK (first_layer_nozzle_temp_c BETWEEN 150 AND 500),
    bed_temp_c          INTEGER CHECK (bed_temp_c BETWEEN 0 AND 150),
    print_speed_mm_s    INTEGER CHECK (print_speed_mm_s > 0),
    max_volumetric_speed_mm3_s NUMERIC CHECK (max_volumetric_speed_mm3_s > 0),
    flow_ratio          NUMERIC CHECK (flow_ratio BETWEEN 0.5 AND 1.5),
    pressure_advance    NUMERIC CHECK (pressure_advance BETWEEN 0 AND 2),
    retraction_length_mm NUMERIC CHECK (retraction_length_mm >= 0),
    retraction_speed_mm_s INTEGER CHECK (retraction_speed_mm_s > 0),
    fan_speed_pct       INTEGER CHECK (fan_speed_pct BETWEEN 0 AND 100),
    drying_temp_c       INTEGER CHECK (drying_temp_c BETWEEN 30 AND 150),
    drying_time_min     INTEGER CHECK (drying_time_min > 0),
    notes               TEXT,
    verified_at         TEXT,
    created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
-- One row per (filament, printer), including one "any printer" row.
CREATE UNIQUE INDEX tuned_settings_filament_printer_uq
    ON tuned_settings (filament_id, ifnull(printer_id, x''));
CREATE INDEX tuned_settings_printer_idx ON tuned_settings (printer_id);

CREATE TABLE spools (
    id                  BLOB PRIMARY KEY,
    owner_id            BLOB REFERENCES users (id) ON DELETE CASCADE,
    label_code          TEXT CHECK (length(label_code) BETWEEN 1 AND 16
                                    AND label_code NOT GLOB '*[^A-Za-z0-9-]*'),
    filament_id         BLOB NOT NULL REFERENCES filaments (id) ON DELETE RESTRICT,
    location_id         BLOB REFERENCES locations (id) ON DELETE SET NULL,
    status              TEXT NOT NULL DEFAULT 'sealed'
                        CHECK (status IN ('sealed', 'active', 'drying', 'empty', 'archived')),
    initial_weight_g    NUMERIC NOT NULL CHECK (initial_weight_g > 0),
    remaining_weight_g  NUMERIC NOT NULL CHECK (remaining_weight_g >= 0),
    tare_weight_g       NUMERIC CHECK (tare_weight_g >= 0),
    purchase_price      NUMERIC CHECK (purchase_price >= 0),
    currency            TEXT NOT NULL DEFAULT 'USD'
                        CHECK (length(currency) = 3 AND currency NOT GLOB '*[^A-Z]*'),
    purchase_date       TEXT,
    vendor              TEXT,
    lot_number          TEXT,
    acquisition         TEXT NOT NULL DEFAULT 'bought' CHECK (acquisition IN ('bought', 'gift', 'other')),
    discounted          BOOLEAN NOT NULL DEFAULT 0,
    discount_note       TEXT,
    opened_at           TEXT,
    last_dried_at       TEXT,
    emptied_at          TEXT,
    notes               TEXT,
    created_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at          TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT spools_remaining_le_initial_ck CHECK (remaining_weight_g <= initial_weight_g * 1.10),
    CONSTRAINT spools_emptied_consistent_ck   CHECK (status <> 'empty' OR emptied_at IS NOT NULL),
    CONSTRAINT spools_discount_note_ck        CHECK (discounted OR discount_note IS NULL)
);
CREATE UNIQUE INDEX spools_label_code_uq ON spools (owner_id, lower(label_code))
    WHERE label_code IS NOT NULL;
CREATE INDEX spools_filament_idx ON spools (filament_id);
CREATE INDEX spools_location_idx ON spools (location_id);
CREATE INDEX spools_status_idx   ON spools (status);
CREATE INDEX spools_owner_idx    ON spools (owner_id);

CREATE TABLE spool_weight_events (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    spool_id        BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    kind            TEXT NOT NULL
                    CHECK (kind IN ('initial', 'print', 'quick_adjust', 'weigh_in', 'correction')),
    delta_g         NUMERIC NOT NULL,
    weight_after_g  NUMERIC NOT NULL CHECK (weight_after_g >= 0),
    gross_reading_g NUMERIC CHECK (gross_reading_g >= 0),
    print_name      TEXT,
    note            TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT weight_events_weigh_in_has_reading_ck
        CHECK (kind <> 'weigh_in' OR gross_reading_g IS NOT NULL)
);
CREATE INDEX spool_weight_events_spool_time_idx ON spool_weight_events (spool_id, created_at DESC);

CREATE TABLE humidity_readings (
    id              BLOB PRIMARY KEY,
    spool_id        BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    measured_at     TEXT NOT NULL,
    humidity_pct    NUMERIC NOT NULL CHECK (humidity_pct BETWEEN 0 AND 100),
    temperature_c   NUMERIC CHECK (temperature_c BETWEEN -40 AND 150),
    note            TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX humidity_readings_spool_idx ON humidity_readings (spool_id, measured_at DESC);

CREATE TABLE equipment (
    id              BLOB PRIMARY KEY,
    owner_id        BLOB REFERENCES users (id) ON DELETE CASCADE,
    category        TEXT NOT NULL CHECK (category IN ('equipment', 'accessory')),
    kind            TEXT,
    name            TEXT NOT NULL CHECK (length(trim(name)) > 0),
    brand_id        BLOB REFERENCES brands (id) ON DELETE RESTRICT,
    printer_id      BLOB REFERENCES printers (id) ON DELETE SET NULL,
    model           TEXT,
    quantity        INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 0),
    retired         BOOLEAN NOT NULL DEFAULT 0,
    acquisition     TEXT NOT NULL DEFAULT 'bought' CHECK (acquisition IN ('bought', 'gift', 'other')),
    acquired_on     TEXT,
    acquired_from   TEXT,
    price           NUMERIC CHECK (price >= 0),
    currency        TEXT NOT NULL DEFAULT 'USD'
                    CHECK (length(currency) = 3 AND currency NOT GLOB '*[^A-Z]*'),
    discounted      BOOLEAN NOT NULL DEFAULT 0,
    discount_note   TEXT,
    notes           TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT equipment_discount_note_ck CHECK (discounted OR discount_note IS NULL)
);
CREATE INDEX equipment_brand_idx ON equipment (brand_id);
CREATE INDEX equipment_printer_idx ON equipment (printer_id);
CREATE INDEX equipment_owner_idx ON equipment (owner_id);

CREATE TABLE photos (
    id              BLOB PRIMARY KEY,
    spool_id        BLOB REFERENCES spools (id) ON DELETE CASCADE,
    filament_id     BLOB REFERENCES filaments (id) ON DELETE CASCADE,
    equipment_id    BLOB REFERENCES equipment (id) ON DELETE CASCADE,
    file_name       TEXT NOT NULL UNIQUE,
    content_type    TEXT NOT NULL,
    size_bytes      INTEGER NOT NULL CHECK (size_bytes > 0),
    original_name   TEXT,
    caption         TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT photos_one_owner_ck CHECK (
        (spool_id IS NOT NULL) + (filament_id IS NOT NULL) + (equipment_id IS NOT NULL) = 1)
);
CREATE INDEX photos_spool_idx ON photos (spool_id) WHERE spool_id IS NOT NULL;
CREATE INDEX photos_filament_idx ON photos (filament_id) WHERE filament_id IS NOT NULL;
CREATE INDEX photos_equipment_idx ON photos (equipment_id) WHERE equipment_id IS NOT NULL;

CREATE TABLE prints (
    id              BLOB PRIMARY KEY,
    owner_id        BLOB REFERENCES users (id) ON DELETE CASCADE,
    name            TEXT NOT NULL CHECK (length(trim(name)) > 0),
    slicer          TEXT,
    printer_preset  TEXT,
    fingerprint     TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX prints_created_idx ON prints (created_at DESC);
CREATE INDEX prints_fingerprint_idx ON prints (fingerprint, created_at DESC);
CREATE INDEX prints_owner_idx ON prints (owner_id, created_at DESC);

CREATE TABLE print_slots (
    print_id        BLOB NOT NULL REFERENCES prints (id) ON DELETE CASCADE,
    slot            INTEGER NOT NULL CHECK (slot >= 1),
    grams           NUMERIC NOT NULL CHECK (grams > 0),
    profile_name    TEXT,
    filament_type   TEXT,
    color_hex       TEXT,
    status          TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'logged', 'skipped')),
    spool_id        BLOB REFERENCES spools (id) ON DELETE SET NULL,
    weight_event_id INTEGER REFERENCES spool_weight_events (id) ON DELETE SET NULL,
    PRIMARY KEY (print_id, slot)
);
CREATE INDEX print_slots_pending_idx ON print_slots (print_id) WHERE status = 'pending';

CREATE TABLE slicer_profiles (
    owner_id    BLOB REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    filament_id BLOB NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX slicer_profiles_owner_name_uq ON slicer_profiles (owner_id, name);
CREATE INDEX slicer_profiles_filament_idx ON slicer_profiles (filament_id);
