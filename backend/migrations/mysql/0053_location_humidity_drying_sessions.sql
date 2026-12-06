-- A humidity reading can belong to a location (a dry box, an AMS, a shelf)
-- instead of one spool, and then goes for the spools kept there. Exactly
-- one of the two is set: MySQL won't CHECK columns whose foreign keys
-- cascade, so the app enforces it.
ALTER TABLE humidity_readings MODIFY spool_id BINARY(16) NULL;
ALTER TABLE humidity_readings ADD COLUMN location_id BINARY(16);
ALTER TABLE humidity_readings ADD KEY humidity_readings_location_idx (location_id, measured_at);
ALTER TABLE humidity_readings ADD CONSTRAINT humidity_readings_location_fk
    FOREIGN KEY (location_id) REFERENCES locations (id) ON DELETE CASCADE;

-- Each time a spool went to dry: at what temperature, for how long it was
-- meant to, in which dryer, and when and how it ended. Spools put in
-- together share `batch_id`.
CREATE TABLE drying_sessions (
    id             BINARY(16) PRIMARY KEY,
    spool_id       BINARY(16) NOT NULL,
    batch_id       BINARY(16) NOT NULL,
    dryer_id       BINARY(16),
    temperature_c  SMALLINT CHECK (temperature_c BETWEEN 20 AND 150),
    planned_min    INT CHECK (planned_min > 0),
    started_at     DATETIME(6) NOT NULL,
    ended_at       DATETIME(6),
    -- `timer` when the planned time ran out, `hand` when someone ended it.
    ended_by       VARCHAR(10) CHECK (ended_by IN ('timer', 'hand')),
    note           TEXT,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY drying_sessions_spool_idx (spool_id, started_at),
    KEY drying_sessions_open_idx (ended_at),
    CONSTRAINT drying_sessions_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE,
    CONSTRAINT drying_sessions_dryer_fk FOREIGN KEY (dryer_id) REFERENCES equipment (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
