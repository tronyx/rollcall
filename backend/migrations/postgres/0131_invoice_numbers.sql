-- Invoices have numbers of their own: an order gets the next one the first
-- time it is past Quote (and not cancelled), and keeps it, so a shop's
-- invoices have no gaps and none is given twice. Orders already past Quote
-- are numbered now, in the order of their order numbers; cancelled ones,
-- which may never have been invoiced, are left out.
ALTER TABLE orders ADD COLUMN invoice_number INTEGER;
ALTER TABLE order_numbers ADD COLUMN last_invoice INTEGER DEFAULT 0;
UPDATE orders SET invoice_number = (
    SELECT r.n FROM (
        SELECT id, ROW_NUMBER() OVER (PARTITION BY owner_id ORDER BY number) AS n
        FROM orders WHERE status NOT IN ('quote', 'cancelled')
    ) r WHERE r.id = orders.id
) WHERE status NOT IN ('quote', 'cancelled');
UPDATE order_numbers SET last_invoice = coalesce(
    (SELECT max(o.invoice_number) FROM orders o WHERE o.owner_id = order_numbers.owner_id), 0);
CREATE UNIQUE INDEX orders_invoice_number_idx ON orders (owner_id, invoice_number);
