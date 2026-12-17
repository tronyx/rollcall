-- Filament dryers get their own list, like printers, each with its slots.
-- A drying session says which dryer and which slot its spool is in, and
-- keeps the dryer's name for the history after the dryer is gone.
CREATE TABLE dryers (
    id          UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    model       TEXT,
    slots       INTEGER NOT NULL CHECK (slots BETWEEN 1 AND 32),
    notes       TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX dryers_name_ci_uq ON dryers (owner_id, lower(name));

-- Until now a session's dryer was an equipment item. Each one used that
-- way becomes a dryer with the same id, with a slot for each spool drying
-- in it now (at least one, at most 32). A name that two of them share
-- gets " (2)", " (3)" on the later ones (cut to 190 characters first, so
-- it fits where a name is at most 200).
INSERT INTO dryers (id, owner_id, name, model, slots, notes, created_at, updated_at)
SELECT e.id, e.owner_id,
       CASE WHEN e.n = 1 THEN e.name ELSE left(e.name, 190) || ' (' || e.n || ')' END,
       e.model, e.slots, e.notes, e.created_at, e.updated_at
FROM (
    SELECT e.*,
           row_number() OVER (PARTITION BY e.owner_id, lower(e.name)
                              ORDER BY e.created_at, e.id) AS n,
           least(32, greatest(1, (SELECT count(*) FROM drying_sessions d
                                  WHERE d.dryer_id = e.id AND d.ended_at IS NULL))) AS slots
    FROM equipment e
    WHERE e.owner_id IS NOT NULL
      AND e.id IN (SELECT dryer_id FROM drying_sessions)
) e;

-- The slot a session's spool is in, and the dryer's name when it started,
-- kept for the history. `ended_by` can be `other` now: the spool left the
-- Drying status some other way.
ALTER TABLE drying_sessions ADD COLUMN slot INTEGER CHECK (slot BETWEEN 1 AND 32);
ALTER TABLE drying_sessions ADD COLUMN dryer_name TEXT;
ALTER TABLE drying_sessions DROP CONSTRAINT drying_sessions_ended_by_ck;
ALTER TABLE drying_sessions ADD CONSTRAINT drying_sessions_ended_by_ck
    CHECK (ended_by IN ('timer', 'hand', 'other'));

-- A spool dries in one session at a time. Should one have two running
-- from before, all but the newest are over now, as `other`.
UPDATE drying_sessions d SET ended_at = now(), ended_by = 'other'
FROM (
    SELECT id, row_number() OVER (PARTITION BY spool_id ORDER BY started_at DESC, id DESC) AS k
    FROM drying_sessions
    WHERE ended_at IS NULL
) r
WHERE r.id = d.id AND r.k > 1;

UPDATE drying_sessions d SET dryer_name = e.name
FROM equipment e
WHERE e.id = d.dryer_id;

-- Sessions running in a dryer get slots 1, 2, 3 in the order they started;
-- finished ones have none.
UPDATE drying_sessions d SET slot = r.n
FROM (
    SELECT id, row_number() OVER (PARTITION BY dryer_id ORDER BY started_at, id) AS n
    FROM drying_sessions
    WHERE ended_at IS NULL AND dryer_id IN (SELECT id FROM dryers)
) r
WHERE r.id = d.id AND r.n <= 32;

-- A session whose dryer didn't move (it had no owner) keeps only its name.
UPDATE drying_sessions SET dryer_id = NULL
WHERE dryer_id IS NOT NULL AND dryer_id NOT IN (SELECT id FROM dryers);

ALTER TABLE drying_sessions DROP CONSTRAINT drying_sessions_dryer_id_fkey;
ALTER TABLE drying_sessions ADD CONSTRAINT drying_sessions_dryer_id_fkey
    FOREIGN KEY (dryer_id) REFERENCES dryers (id) ON DELETE SET NULL;
-- One spool in a slot at a time.
CREATE UNIQUE INDEX drying_sessions_open_slot_uq ON drying_sessions (dryer_id, slot)
    WHERE ended_at IS NULL;
-- One running session per spool.
CREATE UNIQUE INDEX drying_sessions_open_spool_uq ON drying_sessions (spool_id)
    WHERE ended_at IS NULL;

-- The dryers moved out of the equipment list (their photos and wear go too).
DELETE FROM equipment WHERE id IN (SELECT id FROM dryers);
