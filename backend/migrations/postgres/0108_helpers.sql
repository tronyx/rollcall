-- Helpers: a small program on someone's own network that connects out to
-- Rollcall, so Rollcall can reach the printers there through it. A helper
-- belongs to the whole Rollcall, not to one account; created_by only says
-- who added it.
--
-- A helper is added with a pairing code, kept as its SHA-256 in code_hash
-- and good until code_expires_at. A row with a code and no key is waiting
-- to be paired. Pairing sets key_hash, the SHA-256 of the helper's own key
-- (like the API tokens), and clears the code, so a code works once.
--
-- platform, version and protocol are what the helper said about itself the
-- last time it connected.
CREATE TABLE helpers (
    id              UUID PRIMARY KEY DEFAULT uuidv7(),
    name            TEXT NOT NULL CHECK (btrim(name) <> ''),
    key_hash        BYTEA UNIQUE,
    code_hash       BYTEA UNIQUE,
    code_expires_at TIMESTAMPTZ,
    platform        TEXT,
    version         TEXT,
    protocol        INTEGER,
    created_by      UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at    TIMESTAMPTZ
);

-- The helper a printer's connection goes through. Null: Rollcall connects
-- to the printer itself. A helper that connections still use can't be
-- deleted: removing one turns those connections off first, so none of them
-- goes on to connect another way.
ALTER TABLE printer_connections
    ADD COLUMN helper_id UUID REFERENCES helpers (id) ON DELETE RESTRICT;
CREATE INDEX printer_connections_helper_id_idx ON printer_connections (helper_id);
