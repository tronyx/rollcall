-- More materials for the list: PCTG, PP, PPS, PET and the fibre-filled
-- nylons and others that product pages, catalogs and CSV files name. Each
-- is added only when the list has no material with its code, so a list that
-- already has one keeps it as it is (HIPS and PVA are here in case they
-- were lost). Figures are typical published ones, as for the first materials.
-- From this version anyone adds a material by using it, and admins add,
-- rename and remove them in Settings.

INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PCTG', 'PCTG', 'PETG', 1.23, 65, 480, false, 240, 270, 70, 90, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PCTG');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PET', 'PET', 'PETG', 1.34, 65, 480, false, 250, 280, 70, 90, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PET');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PET-CF', 'PET Carbon Fiber', 'PETG', 1.29, 80, 480, true, 260, 290, 80, 100, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PET-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'ABS-GF', 'ABS Glass Fiber', 'ABS', 1.08, 80, 480, true, 240, 270, 90, 110, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'ABS-GF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'ASA-CF', 'ASA Carbon Fiber', 'ASA', 1.10, 80, 480, true, 250, 280, 90, 110, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'ASA-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'TPE', 'TPE', 'TPU', 1.20, 55, 480, false, 210, 240, 30, 60, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'TPE');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PA6', 'Nylon 6 (PA6)', 'PA', 1.14, 80, 720, false, 250, 290, 70, 100, 3
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PA6');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PA12', 'Nylon 12 (PA12)', 'PA', 1.02, 80, 720, false, 240, 270, 70, 100, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PA12');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PA6-CF', 'PA6 Carbon Fiber', 'PA', 1.09, 80, 720, true, 260, 300, 80, 100, 3
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PA6-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PA6-GF', 'PA6 Glass Fiber', 'PA', 1.14, 80, 720, true, 260, 300, 80, 100, 3
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PA6-GF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PA12-CF', 'PA12 Carbon Fiber', 'PA', 1.06, 80, 720, true, 250, 290, 70, 100, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PA12-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PAHT-CF', 'PAHT Carbon Fiber', 'PA', 1.06, 80, 720, true, 260, 300, 80, 100, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PAHT-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PPA-CF', 'PPA Carbon Fiber', 'PA', 1.19, 100, 720, true, 280, 320, 90, 110, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PPA-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PC-ABS', 'PC-ABS', 'PC', 1.12, 80, 480, false, 250, 280, 90, 110, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PC-ABS');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PC-CF', 'PC Carbon Fiber', 'PC', 1.22, 80, 480, true, 260, 300, 100, 120, 7
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PC-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PP', 'Polypropylene (PP)', 'PP', 0.90, 55, 360, false, 220, 250, 80, 100, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PP');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PP-CF', 'PP Carbon Fiber', 'PP', 0.95, 60, 480, true, 230, 260, 80, 100, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PP-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PP-GF', 'PP Glass Fiber', 'PP', 1.00, 60, 480, true, 230, 260, 80, 100, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PP-GF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PPS', 'PPS', 'PPS', 1.35, 100, 480, false, 310, 340, 100, 120, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PPS');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PPS-CF', 'PPS Carbon Fiber', 'PPS', 1.26, 100, 480, true, 310, 340, 100, 120, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PPS-CF');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PVB', 'PVB', 'PVB', 1.08, 50, 480, false, 190, 220, 60, 80, 14
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PVB');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'BVOH', 'BVOH (support)', 'PVA', 1.14, 55, 480, false, 190, 220, 45, 60, 2
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'BVOH');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'HIPS', 'HIPS', 'HIPS', 1.04, 60, 240, false, 220, 250, 90, 110, 30
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'HIPS');
INSERT INTO materials (id, code, display_name, family, density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, default_bed_temp_max_c, dry_after_days)
SELECT UNHEX(REPLACE(UUID(), '-', '')), 'PVA', 'PVA (support)', 'PVA', 1.23, 55, 480, false, 190, 220, 45, 60, 2
FROM (SELECT 1) AS one
WHERE NOT EXISTS (SELECT 1 FROM materials WHERE code = 'PVA');
