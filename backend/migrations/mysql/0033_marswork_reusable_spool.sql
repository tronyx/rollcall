-- Marswork's reusable spool for the starting list: 203 g empty, weighed on
-- eight spools that all came in at 203 g. Skipped when the list already has a
-- Marswork spool under any name that starts with Marswork.

INSERT INTO reusable_spools (id, name, weight_g)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'Marswork reusable spool', 203
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM reusable_spools WHERE lower(name) LIKE 'marswork%');
