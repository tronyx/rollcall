-- "Pending pickup": printed and waiting for the customer to collect it.
ALTER TABLE orders DROP CONSTRAINT orders_status_ck;
ALTER TABLE orders ADD CONSTRAINT orders_status_ck CHECK (status IN
    ('quote', 'confirmed', 'printing', 'ready', 'pickup', 'shipped', 'completed', 'cancelled'));
