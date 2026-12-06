-- A humidity reading can belong to a location (a dry box, an AMS, a shelf)
-- instead of one spool, and then goes for the spools kept there. SQLite
-- can't drop NOT NULL, so the table is rebuilt.
CREATE TABLE humidity_readings_new (
    id              BLOB PRIMARY KEY,
    spool_id        BLOB REFERENCES spools (id) ON DELETE CASCADE,
    location_id     BLOB REFERENCES locations (id) ON DELETE CASCADE,
    measured_at     TEXT NOT NULL,
    humidity_pct    NUMERIC NOT NULL CHECK (humidity_pct BETWEEN 0 AND 100),
    temperature_c   NUMERIC CHECK (temperature_c BETWEEN -40 AND 150),
    note            TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    CONSTRAINT humidity_readings_target_ck CHECK ((spool_id IS NULL) <> (location_id IS NULL))
);
INSERT INTO humidity_readings_new
    (id, spool_id, measured_at, humidity_pct, temperature_c, note, created_at)
SELECT id, spool_id, measured_at, humidity_pct, temperature_c, note, created_at
FROM humidity_readings;
DROP TABLE humidity_readings;
ALTER TABLE humidity_readings_new RENAME TO humidity_readings;
CREATE INDEX humidity_readings_spool_idx ON humidity_readings (spool_id, measured_at DESC);
CREATE INDEX humidity_readings_location_idx ON humidity_readings (location_id, measured_at DESC);

-- Each time a spool went to dry: at what temperature, for how long it was
-- meant to, in which dryer, and when and how it ended. Spools put in
-- together share `batch_id`.
CREATE TABLE drying_sessions (
    id             BLOB PRIMARY KEY,
    spool_id       BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    batch_id       BLOB NOT NULL,
    dryer_id       BLOB REFERENCES equipment (id) ON DELETE SET NULL,
    temperature_c  INTEGER CHECK (temperature_c BETWEEN 20 AND 150),
    planned_min    INTEGER CHECK (planned_min > 0),
    started_at     TEXT NOT NULL,
    ended_at       TEXT,
    -- `timer` when the planned time ran out, `hand` when someone ended it.
    ended_by       TEXT CHECK (ended_by IN ('timer', 'hand')),
    note           TEXT,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX drying_sessions_spool_idx ON drying_sessions (spool_id, started_at DESC);
CREATE INDEX drying_sessions_open_idx ON drying_sessions (ended_at) WHERE ended_at IS NULL;
