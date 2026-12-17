-- A spool could be set to Drying through the API, a spreadsheet or a
-- backup without a drying session, and then dried with no run, no history
-- and no end. Every way into Drying starts a session now. Each spool that
-- is drying without one running gets one: in no dryer or slot, at the
-- temperature and for the time its filament (or else its material) says,
-- as the Dry dialog starts from. It starts at the later of when the
-- activity feed last says its status went to Drying and when the
-- notifications first saw it drying (the feed can name an earlier time it
-- dried), else at its last change. `due`: its time is up already, taken
-- once so every statement below agrees. The work table has a primary key
-- (some servers require one) and is dropped first should a run that
-- failed part way have left it: MySQL commits each statement here on its
-- own.
DROP TABLE IF EXISTS drying_runs_to_start;
CREATE TABLE drying_runs_to_start (
    id             BINARY(16) PRIMARY KEY,
    spool_id       BINARY(16) NOT NULL,
    owner_id       BINARY(16) NOT NULL,
    started_at     DATETIME(6) NOT NULL,
    temperature_c  SMALLINT,
    planned_min    INT,
    ends_at        DATETIME(6),
    due            TINYINT NOT NULL
) DEFAULT CHARSET = utf8mb4;
INSERT INTO drying_runs_to_start
    (id, spool_id, owner_id, started_at, temperature_c, planned_min, ends_at, due)
SELECT UNHEX(REPLACE(UUID(), '-', '')), e.spool_id, e.owner_id, e.started_at,
       e.temperature_c, e.planned_min, e.ends_at,
       CASE WHEN e.ends_at <= CURRENT_TIMESTAMP(6) THEN 1 ELSE 0 END
FROM (
    SELECT w.spool_id, w.owner_id, w.started_at, w.temperature_c, w.planned_min,
           DATE_ADD(w.started_at, INTERVAL w.planned_min MINUTE) AS ends_at
    FROM (
        SELECT r.spool_id, r.owner_id,
               coalesce(GREATEST(r.feed, r.mark), r.feed, r.mark, r.updated_at) AS started_at,
               CASE WHEN r.temp BETWEEN 20 AND 150 THEN r.temp END AS temperature_c,
               CASE WHEN r.mins BETWEEN 1 AND 10080 THEN r.mins END AS planned_min
        FROM (
            SELECT s.id AS spool_id, s.owner_id, s.updated_at,
                   (SELECT max(a.created_at) FROM activity a
                    WHERE a.spool_id = s.id AND a.action = 'changed'
                      AND (CONCAT(', ', a.detail, ',') LIKE '%, sealed → drying,%'
                           OR CONCAT(', ', a.detail, ',') LIKE '%, active → drying,%'
                           OR CONCAT(', ', a.detail, ',') LIKE '%, empty → drying,%'
                           OR CONCAT(', ', a.detail, ',') LIKE '%, archived → drying,%')) AS feed,
                   (SELECT n.created_at FROM notification_state n
                    WHERE n.owner_id = s.owner_id
                      AND n.event_key = CONCAT('drying:', LOWER(CONCAT_WS('-',
                          SUBSTR(HEX(s.id), 1, 8), SUBSTR(HEX(s.id), 9, 4),
                          SUBSTR(HEX(s.id), 13, 4), SUBSTR(HEX(s.id), 17, 4),
                          SUBSTR(HEX(s.id), 21))))) AS mark,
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
SELECT id, spool_id, UNHEX(REPLACE(UUID(), '-', '')), temperature_c, planned_min, started_at,
       CASE WHEN due = 1 THEN ends_at END, CASE WHEN due = 1 THEN 'timer' END,
       CURRENT_TIMESTAMP(6)
FROM drying_runs_to_start;
UPDATE spools s
JOIN drying_runs_to_start r ON r.spool_id = s.id
SET s.status = 'active', s.last_dried_at = r.ends_at, s.updated_at = CURRENT_TIMESTAMP(6)
WHERE r.due = 1;

-- Those count as told, so upgrading sends no burst of "Drying finished".
-- The notifications' marks for when a spool went to dry go: every drying
-- spool's time is its run's now.
INSERT INTO notification_state (owner_id, event_key, created_at)
SELECT owner_id,
       CONCAT('dried:', LOWER(CONCAT_WS('-', SUBSTR(HEX(id), 1, 8), SUBSTR(HEX(id), 9, 4),
                                        SUBSTR(HEX(id), 13, 4), SUBSTR(HEX(id), 17, 4),
                                        SUBSTR(HEX(id), 21)))),
       CURRENT_TIMESTAMP(6)
FROM drying_runs_to_start
WHERE due = 1;
DELETE FROM notification_state WHERE event_key LIKE 'drying:%';

DROP TABLE drying_runs_to_start;
