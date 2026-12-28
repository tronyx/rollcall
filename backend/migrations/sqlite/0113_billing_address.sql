-- Where an order's invoice is addressed, when not where it ships: one of
-- the customer's addresses. Null bills the address it ships to.
ALTER TABLE orders ADD COLUMN billing_address_id BLOB REFERENCES customer_addresses (id) ON DELETE SET NULL;
