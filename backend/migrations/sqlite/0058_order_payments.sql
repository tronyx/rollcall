-- The ways an account takes payment, shown on its invoices: a name, what
-- the customer needs (an address to send to, say), and any surcharge.
CREATE TABLE payment_methods (
    id              BLOB PRIMARY KEY,
    owner_id        BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name            TEXT NOT NULL CHECK (length(trim(name)) > 0),
    details         TEXT,
    surcharge_pct   NUMERIC NOT NULL DEFAULT 0 CHECK (surcharge_pct BETWEEN 0 AND 100),
    surcharge_flat  NUMERIC NOT NULL DEFAULT 0 CHECK (surcharge_flat >= 0),
    recommended     BOOLEAN NOT NULL DEFAULT 0,
    on_invoices     BOOLEAN NOT NULL DEFAULT 1,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX payment_methods_owner_idx ON payment_methods (owner_id, sort_order);

-- What a customer paid toward an order, and when and how. The method is
-- kept as its name, so a payment outlives the method.
CREATE TABLE order_payments (
    id          BLOB PRIMARY KEY,
    order_id    BLOB NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    amount      NUMERIC NOT NULL CHECK (amount > 0),
    method      TEXT,
    paid_on     TEXT NOT NULL,
    note        TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX order_payments_order_idx ON order_payments (order_id, paid_on);

-- An order marked paid was paid in full the day it was marked; that
-- payment keeps the order's id.
INSERT INTO order_payments (id, order_id, amount, paid_on, created_at)
SELECT id, id, total, substr(paid_at, 1, 10), paid_at FROM (
    SELECT o.id, o.paid_at,
           round(coalesce((SELECT sum(i.quantity * i.unit_price) FROM order_items i
                           WHERE i.order_id = o.id), 0)
                 - o.discount + o.shipping + o.tax, 2) AS total
    FROM orders o WHERE o.paid_at IS NOT NULL
) t
WHERE total > 0;
