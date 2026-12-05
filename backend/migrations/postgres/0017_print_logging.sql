-- Print logging is back: what a slicer upload used, per filament slot, and
-- which Rollcall filament each slicer preset is. The same tables as before
-- they were dropped; prints logged before then are gone.

CREATE TABLE prints (
    id              UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id        UUID REFERENCES users (id) ON DELETE CASCADE,
    name            TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    slicer          TEXT,
    printer_preset  TEXT,
    fingerprint     TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX prints_created_idx ON prints (created_at DESC);
CREATE INDEX prints_fingerprint_idx ON prints (fingerprint, created_at DESC);
CREATE INDEX prints_owner_idx ON prints (owner_id, created_at DESC);

CREATE TABLE print_slots (
    print_id        UUID NOT NULL REFERENCES prints (id) ON DELETE CASCADE,
    slot            SMALLINT NOT NULL CHECK (slot >= 1),
    grams           NUMERIC(8,2) NOT NULL CHECK (grams > 0),
    profile_name    TEXT,
    filament_type   TEXT,
    color_hex       TEXT,
    status          TEXT NOT NULL DEFAULT 'pending'
                    CONSTRAINT print_slots_status_ck CHECK (status IN ('pending', 'logged', 'skipped')),
    spool_id        UUID REFERENCES spools (id) ON DELETE SET NULL,
    weight_event_id BIGINT REFERENCES spool_weight_events (id) ON DELETE SET NULL,
    PRIMARY KEY (print_id, slot)
);
CREATE INDEX print_slots_pending_idx ON print_slots (print_id) WHERE status = 'pending';

CREATE TABLE slicer_profiles (
    owner_id    UUID REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    filament_id UUID NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX slicer_profiles_owner_name_uq ON slicer_profiles (owner_id, name);
CREATE INDEX slicer_profiles_filament_idx ON slicer_profiles (filament_id);
