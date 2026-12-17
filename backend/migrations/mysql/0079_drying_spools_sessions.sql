-- A spool could be set to Drying through the API, a spreadsheet or a
-- backup without a drying session, and then dried with no run, no history
-- and no end. Every way into Drying starts a session now. Each spool that
-- is drying without one running gets one: in no dryer or slot, at the
-- temperature and for the time its filament (or else its material) says,
-- as the Dry dialog starts from. It starts when the activity feed last says
-- its status went to Drying, else when the notifications first saw it
-- drying, else at its last change.
CREATE TABLE drying_runs_to_start AS
SELECT UNHEX(REPLACE(UUID(), '-', '')) AS id, r.spool_id, r.owner_id, r.started_at,
       r.temperature_c, r.planned_min,
       DATE_ADD(r.started_at, INTERVAL r.planned_min MINUTE) AS ends_at
FROM (
    SELECT s.id AS spool_id, s.owner_id,
           coalesce((SELECT max(a.created_at) FROM activity a
                     WHERE a.spool_id = s.id AND a.action = 'changed'
                       AND (CONCAT(', ', a.detail, ',') LIKE '%, sealed → drying,%'
                            OR CONCAT(', ', a.detail, ',') LIKE '%, active → drying,%'
                            OR CONCAT(', ', a.detail, ',') LIKE '%, empty → drying,%'
                            OR CONCAT(', ', a.detail, ',') LIKE '%, archived → drying,%')),
                    (SELECT n.created_at FROM notification_state n
                     WHERE n.owner_id = s.owner_id
                       AND n.event_key = CONCAT('drying:', LOWER(CONCAT_WS('-',
                           SUBSTR(HEX(s.id), 1, 8), SUBSTR(HEX(s.id), 9, 4),
                           SUBSTR(HEX(s.id), 13, 4), SUBSTR(HEX(s.id), 17, 4),
                           SUBSTR(HEX(s.id), 21))))),
                    s.updated_at) AS started_at,
           CASE WHEN coalesce(f.drying_temp_c, m.default_drying_temp_c) BETWEEN 20 AND 150
                THEN coalesce(f.drying_temp_c, m.default_drying_temp_c) END AS temperature_c,
           CASE WHEN coalesce(f.drying_time_min, m.default_drying_time_min) BETWEEN 1 AND 10080
                THEN coalesce(f.drying_time_min, m.default_drying_time_min) END AS planned_min
    FROM spools s
    JOIN filaments f ON f.id = s.filament_id
    JOIN materials m ON m.id = f.material_id
    WHERE s.status = 'drying'
      AND NOT EXISTS (SELECT 1 FROM drying_sessions d
                      WHERE d.spool_id = s.id AND d.ended_at IS NULL)
) r;

-- A run whose time was up before now ended then, by the timer, as it would
-- have: the spool is back to Active, dried at that time.
INSERT INTO drying_sessions
    (id, spool_id, batch_id, temperature_c, planned_min, started_at, ended_at, ended_by,
     created_at)
SELECT id, spool_id, UNHEX(REPLACE(UUID(), '-', '')), temperature_c, planned_min, started_at,
       CASE WHEN ends_at <= CURRENT_TIMESTAMP(6) THEN ends_at END,
       CASE WHEN ends_at <= CURRENT_TIMESTAMP(6) THEN 'timer' END,
       CURRENT_TIMESTAMP(6)
FROM drying_runs_to_start;
UPDATE spools s
JOIN drying_runs_to_start r ON r.spool_id = s.id
SET s.status = 'active', s.last_dried_at = r.ends_at, s.updated_at = CURRENT_TIMESTAMP(6)
WHERE r.ends_at <= CURRENT_TIMESTAMP(6);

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
WHERE ends_at <= CURRENT_TIMESTAMP(6);
DELETE FROM notification_state WHERE event_key LIKE 'drying:%';

DROP TABLE drying_runs_to_start;
