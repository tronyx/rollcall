-- What a shop sells: a product is one model with how it's printed (several
-- plates for one piece, or several pieces from one plate), and options, such
-- as colors, each with its own SKU, filament and price. An order keeps its
-- own copy of what it sold, so changing a product never changes an order.
CREATE TABLE products (
    id               UUID PRIMARY KEY,
    owner_id         UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name             TEXT NOT NULL,
    model_id         UUID REFERENCES models (id) ON DELETE SET NULL,
    plates           INTEGER NOT NULL DEFAULT 1 CHECK (plates > 0),
    pieces_per_plate INTEGER NOT NULL DEFAULT 1 CHECK (pieces_per_plate > 0),
    currency         TEXT NOT NULL,
    notes            TEXT,
    version          INTEGER NOT NULL DEFAULT 1,
    archived_at      TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL,
    updated_at       TIMESTAMPTZ NOT NULL
);
CREATE INDEX products_owner_idx ON products (owner_id);
CREATE INDEX products_model_idx ON products (model_id);

-- sku_key is the SKU in lower case: one shop uses a SKU once.
CREATE TABLE product_options (
    id               UUID PRIMARY KEY,
    owner_id         UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    product_id       UUID NOT NULL REFERENCES products (id) ON DELETE CASCADE,
    sort_order       INTEGER NOT NULL DEFAULT 0,
    name             TEXT,
    sku              TEXT,
    sku_key          TEXT,
    filament_id      UUID REFERENCES filaments (id) ON DELETE SET NULL,
    price            NUMERIC(12,2) NOT NULL CHECK (price >= 0)
);
CREATE UNIQUE INDEX product_options_sku_key ON product_options (owner_id, sku_key);
CREATE INDEX product_options_product_idx ON product_options (product_id, sort_order);
CREATE INDEX product_options_filament_idx ON product_options (filament_id);

-- A lower price each from so many of an option on.
CREATE TABLE product_prices (
    option_id        UUID NOT NULL REFERENCES product_options (id) ON DELETE CASCADE,
    from_quantity    INTEGER NOT NULL CHECK (from_quantity > 1),
    price            NUMERIC(12,2) NOT NULL CHECK (price >= 0),
    PRIMARY KEY (option_id, from_quantity)
);
