-- The ways an account takes payment, shown on its invoices: a name, what
-- the customer needs (an address to send to, say), and any surcharge.
CREATE TABLE payment_methods (
    id              BINARY(16) PRIMARY KEY,
    owner_id        BINARY(16) NOT NULL,
    name            VARCHAR(100) NOT NULL CHECK (length(trim(name)) > 0),
    details         VARCHAR(500),
    surcharge_pct   DECIMAL(5,2) NOT NULL DEFAULT 0 CHECK (surcharge_pct BETWEEN 0 AND 100),
    surcharge_flat  DECIMAL(12,2) NOT NULL DEFAULT 0 CHECK (surcharge_flat >= 0),
    recommended     BOOLEAN NOT NULL DEFAULT false,
    on_invoices     BOOLEAN NOT NULL DEFAULT true,
    sort_order      INT NOT NULL DEFAULT 0,
    created_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY payment_methods_owner_idx (owner_id, sort_order),
    CONSTRAINT payment_methods_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- What a customer paid toward an order, and when and how. The method is
-- kept as its name, so a payment outlives the method.
CREATE TABLE order_payments (
    id          BINARY(16) PRIMARY KEY,
    order_id    BINARY(16) NOT NULL,
    amount      DECIMAL(12,2) NOT NULL CHECK (amount > 0),
    method      VARCHAR(100),
    paid_on     DATE NOT NULL,
    note        VARCHAR(500),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY order_payments_order_idx (order_id, paid_on),
    CONSTRAINT order_payments_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- An order marked paid was paid in full the day it was marked; that
-- payment keeps the order's id.
INSERT INTO order_payments (id, order_id, amount, paid_on, created_at)
SELECT id, id, total, DATE(paid_at), paid_at FROM (
    SELECT o.id, o.paid_at,
           round(coalesce((SELECT sum(i.quantity * i.unit_price) FROM order_items i
                           WHERE i.order_id = o.id), 0)
                 - o.discount + o.shipping + o.tax, 2) AS total
    FROM orders o WHERE o.paid_at IS NOT NULL
) t
WHERE total > 0;
