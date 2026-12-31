-- The boxes and mailers a shop sends orders in: inches, and what one weighs
-- empty in ounces. A flat one has no height.
CREATE TABLE packages (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    length_in   NUMERIC NOT NULL CHECK (length_in > 0),
    width_in    NUMERIC NOT NULL CHECK (width_in > 0),
    height_in   NUMERIC CHECK (height_in > 0),
    weight_oz   NUMERIC NOT NULL DEFAULT 0 CHECK (weight_oz >= 0),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX packages_owner_idx ON packages (owner_id);
-- What one piece of a product weighs.
ALTER TABLE products ADD COLUMN weight_oz NUMERIC;
-- What an order is sent in, and what it weighs packed.
ALTER TABLE orders ADD COLUMN package_id BLOB REFERENCES packages (id) ON DELETE SET NULL;
ALTER TABLE orders ADD COLUMN weight_oz NUMERIC;
