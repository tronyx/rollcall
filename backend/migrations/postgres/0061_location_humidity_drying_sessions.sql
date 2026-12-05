-- A humidity reading can belong to a location (a dry box, an AMS, a shelf)
-- instead of one spool, and then goes for the spools kept there.
ALTER TABLE humidity_readings ALTER COLUMN spool_id DROP NOT NULL;
ALTER TABLE humidity_readings ADD COLUMN location_id UUID REFERENCES locations (id) ON DELETE CASCADE;
ALTER TABLE humidity_readings ADD CONSTRAINT humidity_readings_target_ck
    CHECK ((spool_id IS NULL) <> (location_id IS NULL));
CREATE INDEX humidity_readings_location_idx ON humidity_readings (location_id, measured_at DESC);

-- Each time a spool went to dry: at what temperature, for how long it was
-- meant to, in which dryer, and when and how it ended. Spools put in
-- together share `batch_id`.
CREATE TABLE drying_sessions (
    id             UUID PRIMARY KEY DEFAULT uuidv7(),
    spool_id       UUID NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    batch_id       UUID NOT NULL,
    dryer_id       UUID REFERENCES equipment (id) ON DELETE SET NULL,
    temperature_c  SMALLINT CHECK (temperature_c BETWEEN 20 AND 150),
    planned_min    INTEGER CHECK (planned_min > 0),
    started_at     TIMESTAMPTZ NOT NULL,
    ended_at       TIMESTAMPTZ,
    -- `timer` when the planned time ran out, `hand` when someone ended it.
    ended_by       TEXT CONSTRAINT drying_sessions_ended_by_ck CHECK (ended_by IN ('timer', 'hand')),
    note           TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX drying_sessions_spool_idx ON drying_sessions (spool_id, started_at DESC);
CREATE INDEX drying_sessions_open_idx ON drying_sessions (ended_at) WHERE ended_at IS NULL;
