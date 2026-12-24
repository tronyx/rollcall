-- How an order reaches its customer: ship, pickup or delivery (you drop it
-- off), checked by Rollcall (models::DeliveryMethod) like the status. The
-- new "delivery" status, waiting to be dropped off, needs no change here.
-- An order waiting for pickup, or with Pickup as its carrier, is picked up;
-- every other order made before ships.
ALTER TABLE orders ADD COLUMN delivery_method TEXT NOT NULL DEFAULT 'ship';
UPDATE orders SET delivery_method = 'pickup'
WHERE status = 'pickup' OR lower(trim(carrier)) = 'pickup';
