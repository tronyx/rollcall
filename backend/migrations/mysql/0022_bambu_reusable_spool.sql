-- Bambu Lab's reusable spool for the starting list: 255 g empty with its
-- cardboard core, as shipped (people measure 250-260 g). Skipped when a
-- spool by that name is already on the list.

INSERT INTO reusable_spools (id, name, weight_g)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'Bambu Lab reusable spool', 255
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM reusable_spools WHERE lower(name) = lower('Bambu Lab reusable spool'));
