-- What an order costs besides the filament and power of its prints: what
-- was kept of each payment, postage, packaging and the like, and the time it took.
-- Nullable, so an older backup restores: none is nothing known.
ALTER TABLE payment_methods ADD COLUMN fee_pct DECIMAL(5,2);
ALTER TABLE payment_methods ADD COLUMN fee_flat DECIMAL(12,2);
ALTER TABLE order_payments ADD COLUMN fee DECIMAL(12,2);
-- What sending it cost you. None leaves the shipping charged out of what
-- the order made.
ALTER TABLE orders ADD COLUMN postage DECIMAL(12,2);
ALTER TABLE orders ADD COLUMN labor_minutes INT;
-- Per hour, in the order's currency: its own copy.
ALTER TABLE orders ADD COLUMN labor_rate DECIMAL(12,2);
-- What a new order's time counts for, in your own currency.
ALTER TABLE user_settings ADD COLUMN labor_per_hour DECIMAL(12,2);

CREATE TABLE order_costs (
    id          BINARY(16) PRIMARY KEY,
    order_id    BINARY(16) NOT NULL,
    sort_order  INT NOT NULL,
    label       VARCHAR(100) NOT NULL,
    amount      DECIMAL(12,2) NOT NULL,
    KEY order_costs_order_idx (order_id, sort_order),
    CONSTRAINT order_costs_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
