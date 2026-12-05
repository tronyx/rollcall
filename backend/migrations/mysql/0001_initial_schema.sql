-- =============================================================================
-- Rollcall on MySQL 8.0+ and MariaDB 10.6+: the whole schema, matching
-- PostgreSQL migrations 0001-0009.
--
-- Ids are BINARY(16) UUIDs and times DATETIME(6) in UTC (the app connects
-- with time_zone = '+00:00'). Text compares and sorts with the database's
-- default case-insensitive utf8mb4 collation, so plain unique keys on names
-- ignore case like PostgreSQL's lower(name) indexes. A few unique keys use
-- generated columns where PostgreSQL uses expressions or partial indexes.
-- =============================================================================

CREATE TABLE users (
    id              BINARY(16) PRIMARY KEY,
    username        VARCHAR(40) NOT NULL CHECK (username REGEXP '^[A-Za-z0-9._-]{1,40}$'),
    password_hash   VARCHAR(255) NOT NULL,
    is_admin        BOOLEAN NOT NULL DEFAULT false,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY users_username_key (username)
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE sessions (
    token_hash      VARBINARY(32) PRIMARY KEY,
    user_id         BINARY(16) NOT NULL,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    expires_at      DATETIME(6) NOT NULL,
    KEY sessions_user_id_idx (user_id),
    CONSTRAINT sessions_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE api_tokens (
    id              BINARY(16) PRIMARY KEY,
    user_id         BINARY(16) NOT NULL,
    name            VARCHAR(200) NOT NULL CHECK (trim(name) <> ''),
    token_hash      VARBINARY(32) NOT NULL,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    last_used_at    DATETIME(6),
    UNIQUE KEY api_tokens_token_hash_key (token_hash),
    KEY api_tokens_user_id_idx (user_id),
    CONSTRAINT api_tokens_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- -----------------------------------------------------------------------------
-- Shared lists
-- -----------------------------------------------------------------------------

CREATE TABLE brands (
    id          BINARY(16) PRIMARY KEY,
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    website     TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY brands_name_ci_uq (name)
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE materials (
    id              BINARY(16) PRIMARY KEY,
    code            VARCHAR(40) NOT NULL CHECK (code REGEXP '^[A-Z0-9][A-Z0-9+-]*$'),
    display_name    VARCHAR(200) NOT NULL,
    family          VARCHAR(40) NOT NULL,
    density_g_cm3   DECIMAL(4,2) CHECK (density_g_cm3 > 0),
    default_drying_temp_c     SMALLINT CHECK (default_drying_temp_c BETWEEN 30 AND 150),
    default_drying_time_min   INT CHECK (default_drying_time_min > 0),
    is_abrasive     BOOLEAN NOT NULL DEFAULT false,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY materials_code_uq (code),
    KEY materials_family_idx (family)
) DEFAULT CHARSET = utf8mb4;

INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive) VALUES
    (UNHEX(REPLACE(UUID(), '-', '')), 'PLA',      'PLA',                    'PLA',   1.24, 50, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PLA+',     'PLA+ / Tough PLA',       'PLA',   1.23, 50, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PLA-SILK', 'Silk PLA',               'PLA',   1.24, 50, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PLA-MATTE','Matte PLA',              'PLA',   1.30, 50, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PLA-CF',   'PLA Carbon Fiber',       'PLA',   1.30, 55, 480, true),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PETG',     'PETG',                   'PETG',  1.27, 65, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PETG-CF',  'PETG Carbon Fiber',      'PETG',  1.30, 65, 480, true),
    (UNHEX(REPLACE(UUID(), '-', '')), 'ABS',      'ABS',                    'ABS',   1.04, 80, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'ASA',      'ASA',                    'ASA',   1.07, 80, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'TPU',      'TPU',                    'TPU',   1.21, 55, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PA',       'Nylon (PA)',             'PA',    1.14, 80, 720, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PA-CF',    'Nylon Carbon Fiber',     'PA',    1.20, 80, 720, true),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PC',       'Polycarbonate',          'PC',    1.20, 80, 480, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'HIPS',     'HIPS',                   'HIPS',  1.04, 60, 240, false),
    (UNHEX(REPLACE(UUID(), '-', '')), 'PVA',      'PVA (support)',          'PVA',   1.23, 55, 480, false);

-- Defaults for new accounts, and switches for the whole install. One row.
CREATE TABLE app_settings (
    id                      TINYINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    low_stock_threshold_g   DECIMAL(8,1) NOT NULL DEFAULT 200 CHECK (low_stock_threshold_g >= 0),
    default_currency        CHAR(3) NOT NULL DEFAULT 'USD' CHECK (default_currency REGEXP '^[A-Z]{3}$'),
    registration_enabled    BOOLEAN NOT NULL DEFAULT false,
    updated_at              DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) DEFAULT CHARSET = utf8mb4;
INSERT INTO app_settings (id) VALUES (1);

CREATE TABLE user_settings (
    user_id                 BINARY(16) PRIMARY KEY,
    low_stock_threshold_g   DECIMAL(8,1) NOT NULL DEFAULT 200 CHECK (low_stock_threshold_g >= 0),
    default_currency        CHAR(3) NOT NULL DEFAULT 'USD' CHECK (default_currency REGEXP '^[A-Z]{3}$'),
    updated_at              DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT user_settings_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- -----------------------------------------------------------------------------
-- Each account's inventory
-- -----------------------------------------------------------------------------

CREATE TABLE locations (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16),
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    kind        VARCHAR(20) NOT NULL DEFAULT 'other'
                CHECK (kind IN ('dry_box', 'ams_slot', 'printer', 'dryer', 'shelf', 'other')),
    description TEXT,
    sort_order  INT NOT NULL DEFAULT 0,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY locations_name_ci_uq (owner_id, name),
    CONSTRAINT locations_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE location_shares (
    location_id BINARY(16) NOT NULL,
    user_id     BINARY(16) NOT NULL,
    access      VARCHAR(10) NOT NULL DEFAULT 'view' CHECK (access IN ('view', 'edit')),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (location_id, user_id),
    KEY location_shares_user_idx (user_id),
    CONSTRAINT location_shares_location_fk FOREIGN KEY (location_id) REFERENCES locations (id) ON DELETE CASCADE,
    CONSTRAINT location_shares_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE printers (
    id                  BINARY(16) PRIMARY KEY,
    owner_id            BINARY(16),
    name                VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    model               VARCHAR(200),
    nozzle_diameter_mm  DECIMAL(3,2) NOT NULL DEFAULT 0.40 CHECK (nozzle_diameter_mm > 0),
    is_default          BOOLEAN NOT NULL DEFAULT false,
    notes               TEXT,
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY printers_name_ci_uq (owner_id, name),
    CONSTRAINT printers_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE filaments (
    id                  BINARY(16) PRIMARY KEY,
    owner_id            BINARY(16),
    brand_id            BINARY(16) NOT NULL,
    material_id         BINARY(16) NOT NULL,
    product_name        VARCHAR(200),
    color_name          VARCHAR(200) NOT NULL CHECK (length(trim(color_name)) > 0),
    color_hex           CHAR(7) CHECK (color_hex REGEXP '^#[0-9A-Fa-f]{6}$'),
    color_hex_secondary CHAR(7) CHECK (color_hex_secondary REGEXP '^#[0-9A-Fa-f]{6}$'),
    diameter_mm         DECIMAL(3,2) NOT NULL DEFAULT 1.75 CHECK (diameter_mm IN (1.75, 2.85, 3.00)),
    nominal_weight_g    DECIMAL(8,1) CHECK (nominal_weight_g > 0),
    typical_tare_g      DECIMAL(8,1) CHECK (typical_tare_g >= 0),
    nozzle_temp_min_c   SMALLINT CHECK (nozzle_temp_min_c BETWEEN 150 AND 500),
    nozzle_temp_max_c   SMALLINT CHECK (nozzle_temp_max_c BETWEEN 150 AND 500),
    bed_temp_min_c      SMALLINT CHECK (bed_temp_min_c BETWEEN 0 AND 150),
    bed_temp_max_c      SMALLINT CHECK (bed_temp_max_c BETWEEN 0 AND 150),
    print_speed_min_mm_s SMALLINT CHECK (print_speed_min_mm_s > 0),
    print_speed_max_mm_s SMALLINT CHECK (print_speed_max_mm_s > 0),
    drying_temp_c       SMALLINT CHECK (drying_temp_c BETWEEN 30 AND 150),
    drying_time_min     INT CHECK (drying_time_min > 0),
    density_g_cm3       DECIMAL(4,2) CHECK (density_g_cm3 > 0),
    td_value            DECIMAL(4,1) CHECK (td_value > 0 AND td_value <= 100),
    source_url          VARCHAR(2048),
    image_url           TEXT,
    spec_source         VARCHAR(10) NOT NULL DEFAULT 'manual' CHECK (spec_source IN ('manual', 'scraped', 'llm')),
    scraped_at          DATETIME(6),
    scrape_raw          JSON,
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    -- Keys for the unique indexes below.
    source_url_key      BINARY(32) AS (UNHEX(SHA2(source_url, 256))) STORED,
    product_key         VARCHAR(200) AS (coalesce(product_name, '')) STORED,
    CONSTRAINT filaments_nozzle_range_ck CHECK (nozzle_temp_min_c IS NULL OR nozzle_temp_max_c IS NULL OR nozzle_temp_min_c <= nozzle_temp_max_c),
    CONSTRAINT filaments_bed_range_ck    CHECK (bed_temp_min_c    IS NULL OR bed_temp_max_c    IS NULL OR bed_temp_min_c    <= bed_temp_max_c),
    CONSTRAINT filaments_speed_range_ck  CHECK (print_speed_min_mm_s IS NULL OR print_speed_max_mm_s IS NULL OR print_speed_min_mm_s <= print_speed_max_mm_s),
    KEY filaments_brand_idx (brand_id),
    KEY filaments_material_idx (material_id),
    KEY filaments_owner_idx (owner_id),
    UNIQUE KEY filaments_source_url_uq (owner_id, source_url_key),
    UNIQUE KEY filaments_identity_uq (owner_id, brand_id, material_id, product_key, color_name, diameter_mm),
    CONSTRAINT filaments_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT filaments_brand_fk FOREIGN KEY (brand_id) REFERENCES brands (id) ON DELETE RESTRICT,
    CONSTRAINT filaments_material_fk FOREIGN KEY (material_id) REFERENCES materials (id) ON DELETE RESTRICT
) DEFAULT CHARSET = utf8mb4;

-- One row per (filament, printer), including one "any printer" row. MySQL
-- can't index a column computed from printer_id while printer_id cascades,
-- so the app keeps the pairs unique (repo::tuned::save).
CREATE TABLE tuned_settings (
    id                  BINARY(16) PRIMARY KEY,
    filament_id         BINARY(16) NOT NULL,
    printer_id          BINARY(16),
    nozzle_temp_c       SMALLINT CHECK (nozzle_temp_c BETWEEN 150 AND 500),
    first_layer_nozzle_temp_c SMALLINT CHECK (first_layer_nozzle_temp_c BETWEEN 150 AND 500),
    bed_temp_c          SMALLINT CHECK (bed_temp_c BETWEEN 0 AND 150),
    print_speed_mm_s    SMALLINT CHECK (print_speed_mm_s > 0),
    max_volumetric_speed_mm3_s DECIMAL(5,1) CHECK (max_volumetric_speed_mm3_s > 0),
    flow_ratio          DECIMAL(4,3) CHECK (flow_ratio BETWEEN 0.5 AND 1.5),
    pressure_advance    DECIMAL(5,4) CHECK (pressure_advance BETWEEN 0 AND 2),
    retraction_length_mm DECIMAL(4,2) CHECK (retraction_length_mm >= 0),
    retraction_speed_mm_s SMALLINT CHECK (retraction_speed_mm_s > 0),
    fan_speed_pct       SMALLINT CHECK (fan_speed_pct BETWEEN 0 AND 100),
    drying_temp_c       SMALLINT CHECK (drying_temp_c BETWEEN 30 AND 150),
    drying_time_min     INT CHECK (drying_time_min > 0),
    notes               TEXT,
    verified_at         DATETIME(6),
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY tuned_settings_filament_idx (filament_id, printer_id),
    KEY tuned_settings_printer_idx (printer_id),
    CONSTRAINT tuned_settings_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE,
    CONSTRAINT tuned_settings_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE spools (
    id                  BINARY(16) PRIMARY KEY,
    owner_id            BINARY(16),
    label_code          VARCHAR(16) CHECK (label_code REGEXP '^[A-Za-z0-9-]{1,16}$'),
    filament_id         BINARY(16) NOT NULL,
    location_id         BINARY(16),
    status              VARCHAR(10) NOT NULL DEFAULT 'sealed'
                        CHECK (status IN ('sealed', 'active', 'drying', 'empty', 'archived')),
    initial_weight_g    DECIMAL(8,1) NOT NULL CHECK (initial_weight_g > 0),
    remaining_weight_g  DECIMAL(8,1) NOT NULL CHECK (remaining_weight_g >= 0),
    tare_weight_g       DECIMAL(8,1) CHECK (tare_weight_g >= 0),
    purchase_price      DECIMAL(10,2) CHECK (purchase_price >= 0),
    currency            CHAR(3) NOT NULL DEFAULT 'USD' CHECK (currency REGEXP '^[A-Z]{3}$'),
    purchase_date       DATE,
    vendor              VARCHAR(200),
    lot_number          VARCHAR(200),
    acquisition         VARCHAR(10) NOT NULL DEFAULT 'bought' CHECK (acquisition IN ('bought', 'gift', 'other')),
    discounted          BOOLEAN NOT NULL DEFAULT false,
    discount_note       TEXT,
    opened_at           DATETIME(6),
    last_dried_at       DATETIME(6),
    emptied_at          DATETIME(6),
    notes               TEXT,
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT spools_remaining_le_initial_ck CHECK (remaining_weight_g <= initial_weight_g * 1.10),
    CONSTRAINT spools_emptied_consistent_ck   CHECK (status <> 'empty' OR emptied_at IS NOT NULL),
    CONSTRAINT spools_discount_note_ck        CHECK (discounted OR discount_note IS NULL),
    UNIQUE KEY spools_label_code_uq (owner_id, label_code),
    KEY spools_filament_idx (filament_id),
    KEY spools_location_idx (location_id),
    KEY spools_status_idx (status),
    KEY spools_owner_idx (owner_id),
    CONSTRAINT spools_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT spools_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE RESTRICT,
    CONSTRAINT spools_location_fk FOREIGN KEY (location_id) REFERENCES locations (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE spool_weight_events (
    id              BIGINT AUTO_INCREMENT PRIMARY KEY,
    spool_id        BINARY(16) NOT NULL,
    kind            VARCHAR(20) NOT NULL
                    CHECK (kind IN ('initial', 'print', 'quick_adjust', 'weigh_in', 'correction')),
    delta_g         DECIMAL(8,1) NOT NULL,
    weight_after_g  DECIMAL(8,1) NOT NULL CHECK (weight_after_g >= 0),
    gross_reading_g DECIMAL(8,1) CHECK (gross_reading_g >= 0),
    print_name      TEXT,
    note            TEXT,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT weight_events_weigh_in_has_reading_ck
        CHECK (kind <> 'weigh_in' OR gross_reading_g IS NOT NULL),
    KEY spool_weight_events_spool_time_idx (spool_id, created_at),
    CONSTRAINT spool_weight_events_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE humidity_readings (
    id              BINARY(16) PRIMARY KEY,
    spool_id        BINARY(16) NOT NULL,
    measured_at     DATETIME(6) NOT NULL,
    humidity_pct    DECIMAL(4,1) NOT NULL CHECK (humidity_pct BETWEEN 0 AND 100),
    temperature_c   DECIMAL(4,1) CHECK (temperature_c BETWEEN -40 AND 150),
    note            TEXT,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY humidity_readings_spool_idx (spool_id, measured_at),
    CONSTRAINT humidity_readings_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE equipment (
    id              BINARY(16) PRIMARY KEY,
    owner_id        BINARY(16),
    category        VARCHAR(10) NOT NULL CHECK (category IN ('equipment', 'accessory')),
    kind            VARCHAR(200),
    name            VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    brand_id        BINARY(16),
    printer_id      BINARY(16),
    model           VARCHAR(200),
    quantity        INT NOT NULL DEFAULT 1 CHECK (quantity >= 0),
    retired         BOOLEAN NOT NULL DEFAULT false,
    acquisition     VARCHAR(10) NOT NULL DEFAULT 'bought' CHECK (acquisition IN ('bought', 'gift', 'other')),
    acquired_on     DATE,
    acquired_from   VARCHAR(200),
    price           DECIMAL(10,2) CHECK (price >= 0),
    currency        CHAR(3) NOT NULL DEFAULT 'USD' CHECK (currency REGEXP '^[A-Z]{3}$'),
    discounted      BOOLEAN NOT NULL DEFAULT false,
    discount_note   TEXT,
    notes           TEXT,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT equipment_discount_note_ck CHECK (discounted OR discount_note IS NULL),
    KEY equipment_brand_idx (brand_id),
    KEY equipment_printer_idx (printer_id),
    KEY equipment_owner_idx (owner_id),
    CONSTRAINT equipment_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT equipment_brand_fk FOREIGN KEY (brand_id) REFERENCES brands (id) ON DELETE RESTRICT,
    CONSTRAINT equipment_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

-- Exactly one of spool_id, filament_id and equipment_id is set. MySQL won't
-- CHECK columns whose foreign keys cascade, so the app enforces it.
CREATE TABLE photos (
    id              BINARY(16) PRIMARY KEY,
    spool_id        BINARY(16),
    filament_id     BINARY(16),
    equipment_id    BINARY(16),
    file_name       VARCHAR(255) NOT NULL,
    content_type    VARCHAR(100) NOT NULL,
    size_bytes      INT NOT NULL CHECK (size_bytes > 0),
    original_name   VARCHAR(255),
    caption         TEXT,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY photos_file_name_key (file_name),
    KEY photos_spool_idx (spool_id),
    KEY photos_filament_idx (filament_id),
    KEY photos_equipment_idx (equipment_id),
    CONSTRAINT photos_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE,
    CONSTRAINT photos_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE,
    CONSTRAINT photos_equipment_fk FOREIGN KEY (equipment_id) REFERENCES equipment (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE prints (
    id              BINARY(16) PRIMARY KEY,
    owner_id        BINARY(16),
    name            VARCHAR(500) NOT NULL CHECK (length(trim(name)) > 0),
    slicer          VARCHAR(200),
    printer_preset  VARCHAR(500),
    fingerprint     TEXT NOT NULL,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY prints_created_idx (created_at),
    KEY prints_fingerprint_idx (fingerprint(255), created_at),
    KEY prints_owner_idx (owner_id, created_at),
    CONSTRAINT prints_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE print_slots (
    print_id        BINARY(16) NOT NULL,
    slot            SMALLINT NOT NULL CHECK (slot >= 1),
    grams           DECIMAL(8,2) NOT NULL CHECK (grams > 0),
    profile_name    VARCHAR(500),
    filament_type   VARCHAR(100),
    color_hex       VARCHAR(20),
    status          VARCHAR(10) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'logged', 'skipped')),
    spool_id        BINARY(16),
    weight_event_id BIGINT,
    PRIMARY KEY (print_id, slot),
    CONSTRAINT print_slots_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE CASCADE,
    CONSTRAINT print_slots_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE SET NULL,
    CONSTRAINT print_slots_event_fk FOREIGN KEY (weight_event_id) REFERENCES spool_weight_events (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE slicer_profiles (
    owner_id    BINARY(16),
    name        VARCHAR(500) NOT NULL CHECK (length(trim(name)) > 0),
    filament_id BINARY(16) NOT NULL,
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY slicer_profiles_owner_name_uq (owner_id, name),
    KEY slicer_profiles_filament_idx (filament_id),
    CONSTRAINT slicer_profiles_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT slicer_profiles_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
