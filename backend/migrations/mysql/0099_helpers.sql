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
    id              BINARY(16) PRIMARY KEY,
    name            VARCHAR(200) NOT NULL CHECK (trim(name) <> ''),
    key_hash        VARBINARY(32) NULL,
    code_hash       VARBINARY(32) NULL,
    code_expires_at DATETIME(6) NULL,
    platform        VARCHAR(200) NULL,
    version         VARCHAR(200) NULL,
    protocol        INT NULL,
    created_by      BINARY(16) NULL,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    last_seen_at    DATETIME(6) NULL,
    UNIQUE KEY helpers_key_hash_key (key_hash),
    UNIQUE KEY helpers_code_hash_key (code_hash),
    CONSTRAINT helpers_created_by_fk FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

-- The helper a printer's connection goes through. Null: Rollcall connects
-- to the printer itself. A helper that connections still use can't be
-- deleted: removing one turns those connections off first, so none of them
-- goes on to connect another way.
ALTER TABLE printer_connections ADD COLUMN helper_id BINARY(16) NULL,
    ADD KEY printer_connections_helper_id_idx (helper_id),
    ADD CONSTRAINT printer_connections_helper_fk FOREIGN KEY (helper_id) REFERENCES helpers (id) ON DELETE RESTRICT;
