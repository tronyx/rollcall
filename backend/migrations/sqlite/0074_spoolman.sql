-- The Spoolman-compatible API (/spoolman/<token>/api/v1/...), for Moonraker
-- and the Snapmaker U1 Extended Firmware.

-- Its tokens: each lets a printer read its account's spools, report the
-- filament they use and link NFC tags, and nothing else. Kept apart from
-- api_tokens, so one can't stand in for the other. Stored as the SHA-256 of
-- the secret, like the API tokens.
CREATE TABLE spoolman_tokens (
    id              BLOB PRIMARY KEY,
    user_id         BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name            TEXT NOT NULL CHECK (trim(name) <> ''),
    token_hash      BLOB NOT NULL UNIQUE,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    last_used_at    TEXT
);
CREATE INDEX spoolman_tokens_user_id_idx ON spoolman_tokens (user_id);

-- Spoolman's ids are whole numbers and Rollcall's are UUIDs, so each spool,
-- filament and brand (Spoolman's vendor) gets a number here the first time
-- the API shows it. A number is never given out again, even after its row
-- is deleted (AUTOINCREMENT): a printer that still holds it gets a 404,
-- never another spool.
CREATE TABLE spoolman_spool_ids (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    spool_id    BLOB NOT NULL UNIQUE REFERENCES spools (id) ON DELETE CASCADE
);
CREATE TABLE spoolman_filament_ids (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    filament_id BLOB NOT NULL UNIQUE REFERENCES filaments (id) ON DELETE CASCADE
);
CREATE TABLE spoolman_vendor_ids (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    brand_id    BLOB NOT NULL UNIQUE REFERENCES brands (id) ON DELETE CASCADE
);
