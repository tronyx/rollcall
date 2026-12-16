-- "Assembling": printed in parts that are being put together, between
-- printing and ready.
ALTER TABLE orders DROP CONSTRAINT orders_status_ck;
ALTER TABLE orders ADD CONSTRAINT orders_status_ck CHECK (status IN
    ('quote', 'confirmed', 'printing', 'assembling', 'ready', 'pickup', 'shipped',
     'completed', 'cancelled'));
