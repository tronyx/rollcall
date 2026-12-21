-- A filament's finish is part of what makes it one: Black PETG HF and
-- Black PETG HF in matte are two filaments, so one spool can be matte.
-- No finish counts as one (finish_key is ''), so two plain ones still
-- can't both be.
ALTER TABLE filaments
    ADD COLUMN finish_key VARCHAR(20) AS (coalesce(finish, '')) STORED,
    DROP INDEX filaments_identity_uq,
    ADD UNIQUE KEY filaments_identity_uq
        (owner_id, brand_id, material_id, product_key, color_name, diameter_mm, finish_key);
