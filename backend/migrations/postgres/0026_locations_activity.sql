-- Locations can sit inside another (a dry box on a shelf in the garage)
-- and say how many spools fit. The activity feed records who changed what.

ALTER TABLE locations
    ADD COLUMN parent_id UUID,
    ADD COLUMN capacity INTEGER CONSTRAINT locations_capacity_ck CHECK (capacity IS NULL OR capacity > 0);

CREATE TABLE activity (
    id          UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    actor_id    UUID REFERENCES users (id) ON DELETE SET NULL,
    spool_id    UUID REFERENCES spools (id) ON DELETE SET NULL,
    print_id    UUID REFERENCES prints (id) ON DELETE SET NULL,
    action      TEXT NOT NULL,
    subject     TEXT NOT NULL,
    detail      TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX activity_owner_idx ON activity (owner_id, id);
CREATE INDEX activity_spool_idx ON activity (spool_id);
