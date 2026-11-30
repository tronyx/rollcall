-- Locations can sit inside another (a dry box on a shelf in the garage)
-- and say how many spools fit. The activity feed records who changed what.

ALTER TABLE locations ADD COLUMN parent_id BLOB;
ALTER TABLE locations ADD COLUMN capacity INTEGER CHECK (capacity IS NULL OR capacity > 0);

CREATE TABLE activity (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    actor_id    BLOB REFERENCES users (id) ON DELETE SET NULL,
    spool_id    BLOB REFERENCES spools (id) ON DELETE SET NULL,
    print_id    BLOB REFERENCES prints (id) ON DELETE SET NULL,
    action      TEXT NOT NULL,
    subject     TEXT NOT NULL,
    detail      TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX activity_owner_idx ON activity (owner_id, id);
CREATE INDEX activity_spool_idx ON activity (spool_id);
