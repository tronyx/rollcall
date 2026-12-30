-- The boxes and mailers a shop sends orders in: inches, and what one weighs
-- empty in ounces. A flat one has no height.
CREATE TABLE packages (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    name        VARCHAR(100) NOT NULL CHECK (length(trim(name)) > 0),
    length_in   DECIMAL(6,2) NOT NULL CHECK (length_in > 0),
    width_in    DECIMAL(6,2) NOT NULL CHECK (width_in > 0),
    height_in   DECIMAL(6,2) CHECK (height_in > 0),
    weight_oz   DECIMAL(8,2) NOT NULL DEFAULT 0 CHECK (weight_oz >= 0),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY packages_owner_idx (owner_id),
    CONSTRAINT packages_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
-- What one piece of a product weighs.
ALTER TABLE products ADD COLUMN weight_oz DECIMAL(8,2);
-- What an order is sent in, and what it weighs packed.
ALTER TABLE orders ADD COLUMN package_id BINARY(16);
ALTER TABLE orders ADD COLUMN weight_oz DECIMAL(8,2);
ALTER TABLE orders ADD CONSTRAINT orders_package_fk
    FOREIGN KEY (package_id) REFERENCES packages (id) ON DELETE SET NULL;
