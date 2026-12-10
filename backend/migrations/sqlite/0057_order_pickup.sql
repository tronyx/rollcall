-- "Pending pickup": printed and waiting for the customer to collect it.
-- SQLite can't change a CHECK, so orders is rebuilt. Dropping it deletes
-- its items, their links to prints and its history through their foreign
-- keys, so those are kept aside first and put back after.
CREATE TEMP TABLE keep_order_items AS SELECT * FROM order_items;
CREATE TEMP TABLE keep_order_item_prints AS SELECT * FROM order_item_prints;
CREATE TEMP TABLE keep_order_events AS SELECT * FROM order_events;

CREATE TABLE orders_new (
    id           BLOB PRIMARY KEY,
    owner_id     BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- 1, 2, 3 for each account, as the order is called.
    number       INTEGER NOT NULL CHECK (number > 0),
    customer_id  BLOB REFERENCES customers (id) ON DELETE SET NULL,
    status       TEXT NOT NULL DEFAULT 'quote' CHECK (status IN
            ('quote', 'confirmed', 'printing', 'ready', 'pickup', 'shipped', 'completed', 'cancelled')),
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
    address_id   BLOB REFERENCES customer_addresses (id) ON DELETE SET NULL
);
INSERT INTO orders_new
    (id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
     shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
     updated_at, address_id)
SELECT id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
       shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
       updated_at, address_id
FROM orders;
DROP TABLE orders;
ALTER TABLE orders_new RENAME TO orders;
CREATE UNIQUE INDEX orders_number_uq ON orders (owner_id, number);
CREATE INDEX orders_customer_idx ON orders (customer_id);

INSERT INTO order_items SELECT * FROM keep_order_items;
INSERT INTO order_item_prints SELECT * FROM keep_order_item_prints;
INSERT INTO order_events SELECT * FROM keep_order_events;
DROP TABLE keep_order_items;
DROP TABLE keep_order_item_prints;
DROP TABLE keep_order_events;
