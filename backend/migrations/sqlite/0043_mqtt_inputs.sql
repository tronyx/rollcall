-- Sensors read over the MQTT broker: a topic whose messages are a humidity
-- reading for a spool, or for every open spool in a location, or a scale's
-- weight for a spool.
CREATE TABLE mqtt_inputs (
    id            BLOB PRIMARY KEY,
    owner_id      BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    topic         TEXT NOT NULL CHECK (length(trim(topic)) > 0),
    kind          TEXT NOT NULL CHECK (kind IN ('humidity', 'scale')),
    spool_id      BLOB REFERENCES spools (id) ON DELETE CASCADE,
    location_id   BLOB REFERENCES locations (id) ON DELETE CASCADE,
    -- When it was last heard, and what came of it.
    last_seen_at  TEXT,
    last_result   TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX mqtt_inputs_owner_idx ON mqtt_inputs (owner_id);
