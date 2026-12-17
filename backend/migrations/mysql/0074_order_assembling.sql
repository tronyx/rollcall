-- "Assembling": printed in parts that are being put together, between
-- printing and ready. 0059 named the status CHECK, so it can be dropped
-- and added again in place (DROP CONSTRAINT works on MySQL and MariaDB).
ALTER TABLE orders DROP CONSTRAINT orders_status_ck;
ALTER TABLE orders ADD CONSTRAINT orders_status_ck CHECK (status IN
    ('quote', 'confirmed', 'printing', 'assembling', 'ready', 'pickup', 'shipped',
     'completed', 'cancelled'));
