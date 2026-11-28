-- Fields each account adds to its spools, and their values.
CREATE TABLE custom_fields (
    id          UUID PRIMARY KEY,
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 60),
    kind        TEXT NOT NULL CHECK (kind IN ('text', 'number', 'boolean', 'choice', 'date')),
    -- For kind 'choice': a JSON array of the choices, as text.
    choices     TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TIMESTAMPTZ NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL
);
CREATE UNIQUE INDEX custom_fields_name_uq ON custom_fields (owner_id, lower(name));

CREATE TABLE spool_custom_values (
    field_id    UUID NOT NULL REFERENCES custom_fields (id) ON DELETE CASCADE,
    spool_id    UUID NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    value       TEXT NOT NULL,
    PRIMARY KEY (field_id, spool_id)
);
CREATE INDEX spool_custom_values_spool_idx ON spool_custom_values (spool_id);
