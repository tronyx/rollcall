-- What an order costs besides the filament and power of its prints: what
-- was kept of each payment, postage, packaging and the like, and the time it took.
-- Nullable, so an older backup restores: none is nothing known.
ALTER TABLE payment_methods ADD COLUMN fee_pct NUMERIC;
ALTER TABLE payment_methods ADD COLUMN fee_flat NUMERIC;
ALTER TABLE order_payments ADD COLUMN fee NUMERIC;
-- What sending it cost you. None leaves the shipping charged out of what
-- the order made.
ALTER TABLE orders ADD COLUMN postage NUMERIC;
ALTER TABLE orders ADD COLUMN labor_minutes INTEGER;
-- Per hour, in the order's currency: its own copy.
ALTER TABLE orders ADD COLUMN labor_rate NUMERIC;
-- What a new order's time counts for, in your own currency.
ALTER TABLE user_settings ADD COLUMN labor_per_hour NUMERIC;

CREATE TABLE order_costs (
    id          BLOB PRIMARY KEY,
    order_id    BLOB NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    sort_order  INTEGER NOT NULL,
    label       TEXT NOT NULL,
    amount      NUMERIC NOT NULL
);
CREATE INDEX order_costs_order_idx ON order_costs (order_id, sort_order);
