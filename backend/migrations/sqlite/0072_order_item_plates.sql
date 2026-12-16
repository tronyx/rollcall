-- How many plates one piece of an order's item is printed on, for a model
-- sliced into several plates printed one at a time. Each print counted
-- toward the item is one plate; a piece is printed once all are.
ALTER TABLE order_items ADD COLUMN plates INTEGER NOT NULL DEFAULT 1
    CHECK (plates >= 1);
