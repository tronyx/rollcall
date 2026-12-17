-- The Spoolman-compatible API (/spoolman/<token>/api/v1/...), for Moonraker
-- and the Snapmaker U1 Extended Firmware.

-- Its tokens: each lets a printer read its account's spools, report the
-- filament they use and link NFC tags, and nothing else. Kept apart from
-- api_tokens, so one can't stand in for the other. Stored as the SHA-256 of
-- the secret, like the API tokens.
CREATE TABLE spoolman_tokens (
    id              BINARY(16) PRIMARY KEY,
    user_id         BINARY(16) NOT NULL,
    name            VARCHAR(200) NOT NULL CHECK (trim(name) <> ''),
    token_hash      VARBINARY(32) NOT NULL,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    last_used_at    DATETIME(6),
    UNIQUE KEY spoolman_tokens_token_hash_key (token_hash),
    KEY spoolman_tokens_user_id_idx (user_id),
    CONSTRAINT spoolman_tokens_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- Spoolman's ids are whole numbers and Rollcall's are UUIDs, so each spool,
-- filament and brand (Spoolman's vendor) gets a number here the first time
-- the API shows it. A number is never given out again, even after its row
-- is deleted: a printer that still holds it gets a 404, never another spool.
CREATE TABLE spoolman_spool_ids (
    id          BIGINT AUTO_INCREMENT PRIMARY KEY,
    spool_id    BINARY(16) NOT NULL,
    UNIQUE KEY spoolman_spool_ids_spool_key (spool_id),
    CONSTRAINT spoolman_spool_ids_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
CREATE TABLE spoolman_filament_ids (
    id          BIGINT AUTO_INCREMENT PRIMARY KEY,
    filament_id BINARY(16) NOT NULL,
    UNIQUE KEY spoolman_filament_ids_filament_key (filament_id),
    CONSTRAINT spoolman_filament_ids_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
CREATE TABLE spoolman_vendor_ids (
    id          BIGINT AUTO_INCREMENT PRIMARY KEY,
    brand_id    BINARY(16) NOT NULL,
    UNIQUE KEY spoolman_vendor_ids_brand_key (brand_id),
    CONSTRAINT spoolman_vendor_ids_brand_fk FOREIGN KEY (brand_id) REFERENCES brands (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
