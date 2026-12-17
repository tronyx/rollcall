-- Filament dryers get their own list, like printers, each with its slots.
-- A drying session says which dryer and which slot its spool is in, and
-- keeps the dryer's name for the history after the dryer is gone. The
-- name's collation makes it unique without regard to case.
CREATE TABLE dryers (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    model       VARCHAR(200),
    slots       INT NOT NULL CHECK (slots BETWEEN 1 AND 32),
    notes       TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY dryers_name_ci_uq (owner_id, name),
    CONSTRAINT dryers_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- Until now a session's dryer was an equipment item. Each one used that
-- way becomes a dryer with the same id, with a slot for each spool drying
-- in it now (at least one, at most 32). A name that two of them share
-- (in the column's collation, as the unique key compares) gets " (2)",
-- " (3)" on the later ones (cut to 190 characters first, so it fits).
INSERT INTO dryers (id, owner_id, name, model, slots, notes, created_at, updated_at)
SELECT e.id, e.owner_id,
       CASE WHEN e.n = 1 THEN e.name ELSE CONCAT(LEFT(e.name, 190), ' (', e.n, ')') END,
       e.model, e.slots, e.notes, e.created_at, e.updated_at
FROM (
    SELECT e.id, e.owner_id, e.name, e.model, e.notes, e.created_at, e.updated_at,
           row_number() OVER (PARTITION BY e.owner_id, e.name
                              ORDER BY e.created_at, e.id) AS n,
           LEAST(32, GREATEST(1, (SELECT count(*) FROM drying_sessions d
                                  WHERE d.dryer_id = e.id AND d.ended_at IS NULL))) AS slots
    FROM equipment e
    WHERE e.owner_id IS NOT NULL
      AND e.id IN (SELECT dryer_id FROM drying_sessions)
) e;

-- The sessions point at dryers now, may say a slot, and `ended_by` can be
-- `other`. Its CHECK has no name of ours (MySQL and MariaDB name a
-- column's CHECK differently), so the table is rebuilt. Sessions running
-- in a dryer get slots 1, 2, 3 in the order they started; finished ones
-- have none.
CREATE TABLE drying_sessions_new (
    id             BINARY(16) PRIMARY KEY,
    spool_id       BINARY(16) NOT NULL,
    batch_id       BINARY(16) NOT NULL,
    dryer_id       BINARY(16),
    slot           INT CHECK (slot BETWEEN 1 AND 32),
    -- The dryer's name when the session started, kept for the history.
    dryer_name     VARCHAR(200),
    temperature_c  SMALLINT CHECK (temperature_c BETWEEN 20 AND 150),
    planned_min    INT CHECK (planned_min > 0),
    started_at     DATETIME(6) NOT NULL,
    ended_at       DATETIME(6),
    ended_by       VARCHAR(10),
    note           TEXT,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    -- The slot while the session runs, for the key below: one spool in a
    -- slot at a time (a finished session's NULL never clashes).
    open_slot      INT AS (CASE WHEN ended_at IS NULL THEN slot END) STORED,
    -- 1 while the session runs, for the key added below with spool_id: one
    -- running session per spool. Not spool_id itself: MySQL refuses a stored
    -- generated column made from a column whose foreign key cascades.
    open_spool     TINYINT AS (CASE WHEN ended_at IS NULL THEN 1 END) STORED,
    KEY drying_sessions_spool_idx (spool_id, started_at),
    KEY drying_sessions_open_idx (ended_at),
    UNIQUE KEY drying_sessions_open_slot_uq (dryer_id, open_slot),
    -- `timer` when the planned time ran out, `hand` when someone ended it,
    -- `other` when the spool left the Drying status some other way.
    CONSTRAINT drying_sessions_ended_by_ck CHECK (ended_by IN ('timer', 'hand', 'other')),
    CONSTRAINT drying_sessions_spool_fk2 FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE,
    CONSTRAINT drying_sessions_dryer_fk2 FOREIGN KEY (dryer_id) REFERENCES dryers (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
INSERT INTO drying_sessions_new
    (id, spool_id, batch_id, dryer_id, slot, dryer_name, temperature_c, planned_min,
     started_at, ended_at, ended_by, note, created_at)
SELECT d.id, d.spool_id, d.batch_id, dr.id,
       CASE WHEN dr.id IS NOT NULL AND d.ended_at IS NULL AND d.n <= 32 THEN d.n END,
       e.name, d.temperature_c, d.planned_min, d.started_at, d.ended_at, d.ended_by, d.note,
       d.created_at
FROM (
    SELECT d.id, d.spool_id, d.batch_id, d.dryer_id, d.temperature_c, d.planned_min,
           d.started_at, d.ended_at, d.ended_by, d.note, d.created_at,
           row_number() OVER (PARTITION BY d.dryer_id, d.ended_at IS NULL
                              ORDER BY d.started_at, d.id) AS n
    FROM drying_sessions d
) d
LEFT JOIN equipment e ON e.id = d.dryer_id
LEFT JOIN dryers dr ON dr.id = d.dryer_id;
DROP TABLE drying_sessions;
RENAME TABLE drying_sessions_new TO drying_sessions;

-- A spool dries in one session at a time. Should one have two running
-- from before, all but the newest are over now, as `other`, and leave
-- their slots.
UPDATE drying_sessions d
JOIN (
    SELECT id FROM (
        SELECT id, row_number() OVER (PARTITION BY spool_id
                                      ORDER BY started_at DESC, id DESC) AS k
        FROM drying_sessions
        WHERE ended_at IS NULL
    ) r
    WHERE r.k > 1
) x ON x.id = d.id
SET d.ended_at = CURRENT_TIMESTAMP(6), d.ended_by = 'other', d.slot = NULL;
ALTER TABLE drying_sessions ADD UNIQUE KEY drying_sessions_open_spool_uq (spool_id, open_spool);

-- The dryers moved out of the equipment list (their photos and wear go too).
DELETE FROM equipment WHERE id IN (SELECT id FROM dryers);
