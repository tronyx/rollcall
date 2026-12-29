-- What a shop sells: a product is one model with how it's printed (several
-- plates for one piece, or several pieces from one plate), and options, such
-- as colors, each with its own SKU, filament and price. An order keeps its
-- own copy of what it sold, so changing a product never changes an order.
CREATE TABLE products (
    id               BINARY(16) PRIMARY KEY,
    owner_id         BINARY(16) NOT NULL,
    name             VARCHAR(200) NOT NULL,
    model_id         BINARY(16),
    plates           INT NOT NULL DEFAULT 1 CHECK (plates > 0),
    pieces_per_plate INT NOT NULL DEFAULT 1 CHECK (pieces_per_plate > 0),
    currency         VARCHAR(3) NOT NULL,
    notes            TEXT,
    version          INT NOT NULL DEFAULT 1,
    archived_at      DATETIME(6),
    created_at       DATETIME(6) NOT NULL,
    updated_at       DATETIME(6) NOT NULL,
    CONSTRAINT products_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT products_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
CREATE INDEX products_owner_idx ON products (owner_id);

-- sku_key is the SKU in lower case: one shop uses a SKU once.
CREATE TABLE product_options (
    id               BINARY(16) PRIMARY KEY,
    owner_id         BINARY(16) NOT NULL,
    product_id       BINARY(16) NOT NULL,
    sort_order       INT NOT NULL DEFAULT 0,
    name             VARCHAR(100),
    sku              VARCHAR(100),
    sku_key          VARCHAR(200) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin,
    filament_id      BINARY(16),
    price            DECIMAL(12,2) NOT NULL CHECK (price >= 0),
    CONSTRAINT product_options_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT product_options_product_fk FOREIGN KEY (product_id) REFERENCES products (id) ON DELETE CASCADE,
    CONSTRAINT product_options_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
CREATE UNIQUE INDEX product_options_sku_key ON product_options (owner_id, sku_key);
CREATE INDEX product_options_product_idx ON product_options (product_id, sort_order);

-- A lower price each from so many of an option on.
CREATE TABLE product_prices (
    option_id        BINARY(16) NOT NULL,
    from_quantity    INT NOT NULL CHECK (from_quantity > 1),
    price            DECIMAL(12,2) NOT NULL CHECK (price >= 0),
    PRIMARY KEY (option_id, from_quantity),
    CONSTRAINT product_prices_option_fk FOREIGN KEY (option_id) REFERENCES product_options (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
