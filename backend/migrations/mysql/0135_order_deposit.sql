-- A deposit to pay on an order before work starts: a percent of what it
-- comes to, or an amount of its own. At most one of them is set.
ALTER TABLE orders ADD COLUMN deposit_pct DECIMAL(5,2);
ALTER TABLE orders ADD COLUMN deposit_fixed DECIMAL(12,2);
