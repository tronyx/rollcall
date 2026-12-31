-- Where an order's invoice is addressed, when not where it ships: one of
-- the customer's addresses. Null bills the address it ships to.
ALTER TABLE orders ADD COLUMN billing_address_id UUID REFERENCES customer_addresses (id) ON DELETE SET NULL;
CREATE INDEX orders_billing_address_idx ON orders (billing_address_id);
