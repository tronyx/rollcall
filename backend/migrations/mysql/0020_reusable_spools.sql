-- Reusable spools a refill goes on, and what each weighs empty, so picking
-- one fills in a refill's spool weight.

CREATE TABLE reusable_spools (
    id          BINARY(16) PRIMARY KEY,
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    weight_g    DECIMAL(8,1) NOT NULL CHECK (weight_g >= 0),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY reusable_spools_name_ci_uq (name)
) DEFAULT CHARSET = utf8mb4;
