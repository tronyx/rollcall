-- Reusable spools a refill goes on, and what each weighs empty, so picking
-- one fills in a refill's spool weight.

CREATE TABLE reusable_spools (
    id          UUID PRIMARY KEY DEFAULT uuidv7(),
    name        TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    weight_g    NUMERIC(8,1) NOT NULL CHECK (weight_g >= 0),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX reusable_spools_name_ci_uq ON reusable_spools (lower(name));
