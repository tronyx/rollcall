-- Print logging is back: what a slicer upload used, per filament slot, and
-- which Rollcall filament each slicer preset is. The same tables as before
-- they were dropped; prints logged before then are gone.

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
