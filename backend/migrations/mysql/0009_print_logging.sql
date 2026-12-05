-- Print logging is back: what a slicer upload used, per filament slot, and
-- which Rollcall filament each slicer preset is. The same tables as before
-- they were dropped; prints logged before then are gone.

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
