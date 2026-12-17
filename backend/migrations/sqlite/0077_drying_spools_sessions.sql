-- A spool could be set to Drying through the API, a spreadsheet or a
-- backup without a drying session, and then dried with no run, no history
-- and no end. Every way into Drying starts a session now. Each spool that
-- is drying without one running gets one: in no dryer or slot, at the
-- temperature and for the time its filament (or else its material) says,
-- as the Dry dialog starts from. It starts at the later of when the
-- activity feed last says its status went to Drying and when the
-- notifications first saw it drying (the feed can name an earlier time it
-- dried), else at its last change. `due`: its time is up already, taken
-- once so every statement below agrees.
DROP TABLE IF EXISTS drying_runs_to_start;
CREATE TABLE drying_runs_to_start (
    id             BLOB PRIMARY KEY,
    spool_id       BLOB NOT NULL,
    owner_id       BLOB NOT NULL,
    started_at     TEXT NOT NULL,
    temperature_c  INTEGER,
    planned_min    INTEGER,
    ends_at        TEXT,
    due            INTEGER NOT NULL
);
INSERT INTO drying_runs_to_start
    (id, spool_id, owner_id, started_at, temperature_c, planned_min, ends_at, due)
SELECT randomblob(16), e.spool_id, e.owner_id, e.started_at, e.temperature_c, e.planned_min,
       e.ends_at, coalesce(julianday(e.ends_at) <= julianday('now'), 0)
FROM (
    SELECT w.*,
           CASE WHEN w.planned_min IS NOT NULL
                THEN strftime('%Y-%m-%dT%H:%M:%f+00:00', w.started_at,
                              '+' || w.planned_min || ' minutes') END AS ends_at
    FROM (
        SELECT r.spool_id, r.owner_id,
               coalesce(max(r.feed, r.mark), r.feed, r.mark, r.updated_at) AS started_at,
               CASE WHEN r.temp BETWEEN 20 AND 150 THEN r.temp END AS temperature_c,
               CASE WHEN r.mins BETWEEN 1 AND 10080 THEN r.mins END AS planned_min
        FROM (
            SELECT s.id AS spool_id, s.owner_id, s.updated_at,
                   (SELECT max(a.created_at) FROM activity a
                    WHERE a.spool_id = s.id AND a.action = 'changed'
                      AND (', ' || a.detail || ',' LIKE '%, sealed → drying,%'
                           OR ', ' || a.detail || ',' LIKE '%, active → drying,%'
                           OR ', ' || a.detail || ',' LIKE '%, empty → drying,%'
                           OR ', ' || a.detail || ',' LIKE '%, archived → drying,%')) AS feed,
                   (SELECT n.created_at FROM notification_state n
                    WHERE n.owner_id = s.owner_id
                      AND n.event_key = 'drying:' || lower(
                          substr(hex(s.id), 1, 8) || '-' || substr(hex(s.id), 9, 4) || '-' ||
                          substr(hex(s.id), 13, 4) || '-' || substr(hex(s.id), 17, 4) || '-' ||
                          substr(hex(s.id), 21))) AS mark,
                   coalesce(f.drying_temp_c, m.default_drying_temp_c) AS temp,
                   coalesce(f.drying_time_min, m.default_drying_time_min) AS mins
            FROM spools s
            JOIN filaments f ON f.id = s.filament_id
            JOIN materials m ON m.id = f.material_id
            WHERE s.status = 'drying'
              AND NOT EXISTS (SELECT 1 FROM drying_sessions d
                              WHERE d.spool_id = s.id AND d.ended_at IS NULL)
        ) r
    ) w
) e;

-- A run whose time was up already ended then, by the timer, as it would
-- have: the spool is back to Active, dried at that time.
INSERT INTO drying_sessions
    (id, spool_id, batch_id, temperature_c, planned_min, started_at, ended_at, ended_by,
     created_at)
SELECT id, spool_id, randomblob(16), temperature_c, planned_min, started_at,
       CASE WHEN due THEN ends_at END, CASE WHEN due THEN 'timer' END,
       strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')
FROM drying_runs_to_start;
UPDATE spools
SET status = 'active',
    last_dried_at = (SELECT r.ends_at FROM drying_runs_to_start r WHERE r.spool_id = spools.id),
    updated_at = strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')
WHERE id IN (SELECT spool_id FROM drying_runs_to_start WHERE due);

-- Those count as told, so upgrading sends no burst of "Drying finished".
-- The notifications' marks for when a spool went to dry go: every drying
-- spool's time is its run's now.
INSERT INTO notification_state (owner_id, event_key, created_at)
SELECT owner_id,
       'dried:' || lower(substr(hex(id), 1, 8) || '-' || substr(hex(id), 9, 4) || '-' ||
                         substr(hex(id), 13, 4) || '-' || substr(hex(id), 17, 4) || '-' ||
                         substr(hex(id), 21)),
       strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')
FROM drying_runs_to_start
WHERE due;
DELETE FROM notification_state WHERE event_key LIKE 'drying:%';

DROP TABLE drying_runs_to_start;
