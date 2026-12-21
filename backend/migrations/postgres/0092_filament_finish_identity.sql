-- A filament's finish is part of what makes it one: Black PETG HF and
-- Black PETG HF in matte are two filaments, so one spool can be matte.
-- No finish counts as one, so two plain ones still can't both be.
DROP INDEX filaments_identity_uq;
CREATE UNIQUE INDEX filaments_identity_uq ON filaments
    (owner_id, brand_id, material_id, lower(coalesce(product_name, '')), lower(color_name), diameter_mm,
     coalesce(finish, ''));
