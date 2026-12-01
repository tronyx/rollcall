-- Reusable spools a refill goes on, and what each weighs empty, so picking
-- one fills in a refill's spool weight.

CREATE TABLE reusable_spools (
    id          BLOB PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    weight_g    NUMERIC NOT NULL CHECK (weight_g >= 0),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX reusable_spools_name_ci_uq ON reusable_spools (lower(name));
