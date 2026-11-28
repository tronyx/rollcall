-- Fields each account adds to its spools, and their values.
CREATE TABLE custom_fields (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    -- The default collation ignores case, so the unique key does too.
    name        VARCHAR(60) NOT NULL CHECK (char_length(trim(name)) BETWEEN 1 AND 60),
    kind        VARCHAR(16) NOT NULL CHECK (kind IN ('text', 'number', 'boolean', 'choice', 'date')),
    -- For kind 'choice': a JSON array of the choices, as text.
    choices     TEXT,
    sort_order  INT NOT NULL DEFAULT 0,
    created_at  DATETIME(6) NOT NULL,
    updated_at  DATETIME(6) NOT NULL,
    UNIQUE KEY custom_fields_name_uq (owner_id, name),
    CONSTRAINT custom_fields_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE spool_custom_values (
    field_id    BINARY(16) NOT NULL,
    spool_id    BINARY(16) NOT NULL,
    value       TEXT NOT NULL,
    PRIMARY KEY (field_id, spool_id),
    KEY spool_custom_values_spool_idx (spool_id),
    CONSTRAINT spool_custom_values_field_fk FOREIGN KEY (field_id) REFERENCES custom_fields (id) ON DELETE CASCADE,
    CONSTRAINT spool_custom_values_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
