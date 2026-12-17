-- Filament dryers get their own list, like printers, each with its slots.
-- A drying session says which dryer and which slot its spool is in, and
-- keeps the dryer's name for the history after the dryer is gone.
CREATE TABLE dryers (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    model       TEXT,
    slots       INTEGER NOT NULL CHECK (slots BETWEEN 1 AND 32),
    notes       TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX dryers_name_ci_uq ON dryers (owner_id, lower(name));

-- Until now a session's dryer was an equipment item. Each one used that
-- way becomes a dryer with the same id, with a slot for each spool drying
-- in it now (at least one, at most 32). A name that two of them share
-- gets " (2)", " (3)" on the later ones (cut to 190 characters first, so
-- it fits where a name is at most 200).
INSERT INTO dryers (id, owner_id, name, model, slots, notes, created_at, updated_at)
SELECT e.id, e.owner_id,
       CASE WHEN e.n = 1 THEN e.name ELSE substr(e.name, 1, 190) || ' (' || e.n || ')' END,
       e.model, e.slots, e.notes, e.created_at, e.updated_at
FROM (
    SELECT e.*,
           row_number() OVER (PARTITION BY e.owner_id, lower(e.name)
                              ORDER BY e.created_at, e.id) AS n,
           min(32, max(1, (SELECT count(*) FROM drying_sessions d
                           WHERE d.dryer_id = e.id AND d.ended_at IS NULL))) AS slots
    FROM equipment e
    WHERE e.owner_id IS NOT NULL
      AND e.id IN (SELECT dryer_id FROM drying_sessions)
) e;

-- The sessions point at dryers now, may say a slot, and `ended_by` can be
-- `other`. SQLite can't change a foreign key or a CHECK, so the table is
-- rebuilt. Sessions running in a dryer get slots 1, 2, 3 in the order they
-- started; finished ones have none.
CREATE TABLE drying_sessions_new (
    id             BLOB PRIMARY KEY,
    spool_id       BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    batch_id       BLOB NOT NULL,
    dryer_id       BLOB REFERENCES dryers (id) ON DELETE SET NULL,
    slot           INTEGER CHECK (slot BETWEEN 1 AND 32),
    -- The dryer's name when the session started, kept for the history.
    dryer_name     TEXT,
    temperature_c  INTEGER CHECK (temperature_c BETWEEN 20 AND 150),
    planned_min    INTEGER CHECK (planned_min > 0),
    started_at     TEXT NOT NULL,
    ended_at       TEXT,
    -- `timer` when the planned time ran out, `hand` when someone ended it,
    -- `other` when the spool left the Drying status some other way.
    ended_by       TEXT CHECK (ended_by IN ('timer', 'hand', 'other')),
    note           TEXT,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
INSERT INTO drying_sessions_new
    (id, spool_id, batch_id, dryer_id, slot, dryer_name, temperature_c, planned_min,
     started_at, ended_at, ended_by, note, created_at)
SELECT d.id, d.spool_id, d.batch_id, dr.id,
       CASE WHEN dr.id IS NOT NULL AND d.ended_at IS NULL AND d.n <= 32 THEN d.n END,
       e.name, d.temperature_c, d.planned_min, d.started_at, d.ended_at, d.ended_by, d.note,
       d.created_at
FROM (
    SELECT d.*,
           row_number() OVER (PARTITION BY d.dryer_id, d.ended_at IS NULL
                              ORDER BY d.started_at, d.id) AS n
    FROM drying_sessions d
) d
LEFT JOIN equipment e ON e.id = d.dryer_id
LEFT JOIN dryers dr ON dr.id = d.dryer_id;
DROP TABLE drying_sessions;
ALTER TABLE drying_sessions_new RENAME TO drying_sessions;
CREATE INDEX drying_sessions_spool_idx ON drying_sessions (spool_id, started_at DESC);
CREATE INDEX drying_sessions_open_idx ON drying_sessions (ended_at) WHERE ended_at IS NULL;
-- One spool in a slot at a time.
CREATE UNIQUE INDEX drying_sessions_open_slot_uq ON drying_sessions (dryer_id, slot)
    WHERE ended_at IS NULL;

-- A spool dries in one session at a time. Should one have two running
-- from before, all but the newest are over now, as `other`, and leave
-- their slots.
UPDATE drying_sessions SET ended_at = strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'),
                           ended_by = 'other', slot = NULL
WHERE id IN (
    SELECT id FROM (
        SELECT id, row_number() OVER (PARTITION BY spool_id
                                      ORDER BY started_at DESC, id DESC) AS k
        FROM drying_sessions
        WHERE ended_at IS NULL
    )
    WHERE k > 1
);
CREATE UNIQUE INDEX drying_sessions_open_spool_uq ON drying_sessions (spool_id)
    WHERE ended_at IS NULL;

-- The dryers moved out of the equipment list (their photos and wear go too).
DELETE FROM equipment WHERE id IN (SELECT id FROM dryers);
