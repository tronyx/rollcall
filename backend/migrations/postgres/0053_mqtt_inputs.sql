-- Sensors read over the MQTT broker: a topic whose messages are a humidity
-- reading for a spool, or for every open spool in a location, or a scale's
-- weight for a spool.
CREATE TABLE mqtt_inputs (
    id            UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id      UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    topic         TEXT NOT NULL CHECK (length(btrim(topic)) > 0),
    kind          TEXT NOT NULL
                  CONSTRAINT mqtt_inputs_kind_ck CHECK (kind IN ('humidity', 'scale')),
    spool_id      UUID REFERENCES spools (id) ON DELETE CASCADE,
    location_id   UUID REFERENCES locations (id) ON DELETE CASCADE,
    -- When it was last heard, and what came of it.
    last_seen_at  TIMESTAMPTZ,
    last_result   TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX mqtt_inputs_owner_idx ON mqtt_inputs (owner_id);
