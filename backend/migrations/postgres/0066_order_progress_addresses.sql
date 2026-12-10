-- Pieces of an order item marked printed by hand, besides the prints
-- counted toward it.
ALTER TABLE order_items ADD COLUMN printed_by_hand INTEGER NOT NULL DEFAULT 0
    CHECK (printed_by_hand >= 0);

-- A customer's addresses, each with a name such as Home or Work. An order
-- ships to one of them.
CREATE TABLE customer_addresses (
    id           UUID PRIMARY KEY,
    customer_id  UUID NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
    label        VARCHAR(100) NOT NULL CHECK (length(trim(label)) > 0),
    recipient    VARCHAR(200),
    line1        VARCHAR(1000) NOT NULL CHECK (length(trim(line1)) > 0),
    line2        VARCHAR(300),
    city         VARCHAR(200),
    region       VARCHAR(200),
    postal_code  VARCHAR(40),
    country      VARCHAR(100),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX customer_addresses_customer_idx ON customer_addresses (customer_id);

-- The one address a customer had becomes their first, named Address, with
-- the whole text on its first line; it keeps the customer's id.
INSERT INTO customer_addresses (id, customer_id, label, line1, created_at)
SELECT id, id, 'Address', trim(address), created_at FROM customers
WHERE address IS NOT NULL AND trim(address) <> '';
UPDATE customers SET address = NULL;

ALTER TABLE orders ADD COLUMN address_id UUID
    REFERENCES customer_addresses (id) ON DELETE SET NULL;
UPDATE orders SET address_id = customer_id
WHERE customer_id IN (SELECT id FROM customer_addresses);
