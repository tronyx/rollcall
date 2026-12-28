-- Where an order's invoice is addressed, when not where it ships: one of
-- the customer's addresses. Null bills the address it ships to.
ALTER TABLE orders ADD COLUMN billing_address_id BINARY(16),
    ADD KEY orders_billing_address_idx (billing_address_id),
    ADD CONSTRAINT orders_billing_address_fk FOREIGN KEY (billing_address_id)
        REFERENCES customer_addresses (id) ON DELETE SET NULL;
