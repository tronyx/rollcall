-- Order statuses are checked by Rollcall itself from now on, so a new one
-- never again means rebuilding orders: SQLite can't drop a CHECK, so this
-- is the last rebuild. Dropping orders would delete its items, their links
-- to prints, its history and its payments through their foreign keys, so
-- each is kept aside first and put back after.
CREATE TEMP TABLE keep_order_items AS SELECT * FROM order_items;
CREATE TEMP TABLE keep_order_item_prints AS SELECT * FROM order_item_prints;
CREATE TEMP TABLE keep_order_events AS SELECT * FROM order_events;
CREATE TEMP TABLE keep_order_payments AS SELECT * FROM order_payments;

CREATE TABLE orders_new (
    id           BLOB PRIMARY KEY,
    owner_id     BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- 1, 2, 3 for each account, as the order is called.
    number       INTEGER NOT NULL CHECK (number > 0),
    customer_id  BLOB REFERENCES customers (id) ON DELETE SET NULL,
    -- quote, confirmed, printing, ready, pickup, shipped, completed or
    -- cancelled: checked by Rollcall (models::OrderStatus).
    status       TEXT NOT NULL DEFAULT 'quote',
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
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    address_id   BLOB REFERENCES customer_addresses (id) ON DELETE SET NULL,
    invoice_note TEXT
);
INSERT INTO orders_new
    (id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
     shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
     updated_at, address_id, invoice_note)
SELECT id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
       shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
       updated_at, address_id, invoice_note
FROM orders;
DROP TABLE orders;
ALTER TABLE orders_new RENAME TO orders;
CREATE UNIQUE INDEX orders_number_uq ON orders (owner_id, number);
CREATE INDEX orders_customer_idx ON orders (customer_id);
-- For "Orders that shipped to it keep their customer" when an address goes.
CREATE INDEX orders_address_idx ON orders (address_id);

INSERT INTO order_items SELECT * FROM keep_order_items;
INSERT INTO order_item_prints SELECT * FROM keep_order_item_prints;
INSERT INTO order_events SELECT * FROM keep_order_events;
INSERT INTO order_payments SELECT * FROM keep_order_payments;
DROP TABLE keep_order_items;
DROP TABLE keep_order_item_prints;
DROP TABLE keep_order_events;
DROP TABLE keep_order_payments;

-- Deleting a model or filament sets these to NULL: without an index that
-- reads every order item.
CREATE INDEX order_items_model_idx ON order_items (model_id);
CREATE INDEX order_items_filament_idx ON order_items (filament_id);
