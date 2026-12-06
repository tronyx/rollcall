-- Sensors read over the MQTT broker: a topic whose messages are a humidity
-- reading for a spool, or for every open spool in a location, or a scale's
-- weight for a spool.
CREATE TABLE mqtt_inputs (
    id            BINARY(16) PRIMARY KEY,
    owner_id      BINARY(16) NOT NULL,
    topic         VARCHAR(500) NOT NULL CHECK (length(trim(topic)) > 0),
    kind          VARCHAR(10) NOT NULL CHECK (kind IN ('humidity', 'scale')),
    spool_id      BINARY(16),
    location_id   BINARY(16),
    -- When it was last heard, and what came of it.
    last_seen_at  DATETIME(6),
    last_result   TEXT,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY mqtt_inputs_owner_idx (owner_id),
    CONSTRAINT mqtt_inputs_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT mqtt_inputs_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE,
    CONSTRAINT mqtt_inputs_location_fk FOREIGN KEY (location_id) REFERENCES locations (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
