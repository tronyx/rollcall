-- A first entry for the reusable spools list: Sunlu's reusable spool, 180 g
-- empty. Skipped when a spool by that name is already on the list.

INSERT INTO reusable_spools (id, name, weight_g)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'Sunlu reusable spool', 180
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM reusable_spools WHERE lower(name) = lower('Sunlu reusable spool'));
