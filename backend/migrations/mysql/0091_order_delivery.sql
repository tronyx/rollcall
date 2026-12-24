-- How an order reaches its customer: ship, pickup or delivery (you drop it
-- off), and the "delivery" status: waiting for you to drop it off. An order
-- waiting for pickup, or with Pickup as its carrier, is picked up; every
-- other order made before ships.
ALTER TABLE orders ADD COLUMN delivery_method VARCHAR(10) NOT NULL DEFAULT 'ship';
ALTER TABLE orders ADD CONSTRAINT orders_delivery_method_ck
    CHECK (delivery_method IN ('ship', 'pickup', 'delivery'));
UPDATE orders SET delivery_method = 'pickup'
WHERE status = 'pickup' OR lower(trim(carrier)) = 'pickup';
ALTER TABLE orders DROP CONSTRAINT orders_status_ck;
ALTER TABLE orders ADD CONSTRAINT orders_status_ck CHECK (status IN
    ('quote', 'confirmed', 'printing', 'assembling', 'ready', 'pickup', 'delivery',
     'shipped', 'completed', 'cancelled'));
