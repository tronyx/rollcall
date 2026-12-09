-- Orders: things you sell, for customers, with their items, what they
-- cost to print (from the prints linked to them) and where each order is
-- up to. Off until an account turns Orders on in Settings.

ALTER TABLE user_settings ADD COLUMN orders_enabled BOOLEAN NOT NULL DEFAULT 0;

CREATE TABLE customers (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    email       TEXT,
    phone       TEXT,
    address     TEXT,
    notes       TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX customers_owner_idx ON customers (owner_id, lower(name));

CREATE TABLE orders (
    id           BLOB PRIMARY KEY,
    owner_id     BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- 1, 2, 3 for each account, as the order is called.
    number       INTEGER NOT NULL CHECK (number > 0),
    customer_id  BLOB REFERENCES customers (id) ON DELETE SET NULL,
    status       TEXT NOT NULL DEFAULT 'quote' CHECK (status IN
            ('quote', 'confirmed', 'printing', 'ready', 'shipped', 'completed', 'cancelled')),
    -- Where it came from (Etsy, a market stall) and its number there.
    source       TEXT,
    external_ref TEXT,
    currency     TEXT NOT NULL DEFAULT 'USD'
                 CHECK (length(currency) = 3 AND currency NOT GLOB '*[^A-Z]*'),
    discount     NUMERIC NOT NULL DEFAULT 0 CHECK (discount >= 0),
    shipping     NUMERIC NOT NULL DEFAULT 0 CHECK (shipping >= 0),
    tax          NUMERIC NOT NULL DEFAULT 0 CHECK (tax >= 0),
    due_date     TEXT,
    paid_at      TEXT,
    shipped_at   TEXT,
    carrier      TEXT,
    tracking     TEXT,
    notes        TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX orders_number_uq ON orders (owner_id, number);
CREATE INDEX orders_customer_idx ON orders (customer_id);

CREATE TABLE order_items (
    id           BLOB PRIMARY KEY,
    order_id     BLOB NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    sort_order     INTEGER NOT NULL DEFAULT 0,
    description  TEXT NOT NULL CHECK (length(trim(description)) > 0),
    model_id     BLOB REFERENCES models (id) ON DELETE SET NULL,
    filament_id  BLOB REFERENCES filaments (id) ON DELETE SET NULL,
    quantity     INTEGER NOT NULL DEFAULT 1 CHECK (quantity > 0),
    unit_price   NUMERIC NOT NULL DEFAULT 0 CHECK (unit_price >= 0),
    notes        TEXT
);
CREATE INDEX order_items_order_idx ON order_items (order_id, sort_order);

-- The prints made for an item, and how many of it each one made.
CREATE TABLE order_item_prints (
    item_id   BLOB NOT NULL REFERENCES order_items (id) ON DELETE CASCADE,
    print_id  BLOB NOT NULL REFERENCES prints (id) ON DELETE CASCADE,
    pieces    INTEGER NOT NULL DEFAULT 1 CHECK (pieces > 0),
    PRIMARY KEY (item_id, print_id)
);
CREATE INDEX order_item_prints_print_idx ON order_item_prints (print_id);

-- Each change of an order's status, for its history.
CREATE TABLE order_events (
    id          BLOB PRIMARY KEY,
    order_id    BLOB NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    status      TEXT NOT NULL,
    note        TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX order_events_order_idx ON order_events (order_id, created_at);
