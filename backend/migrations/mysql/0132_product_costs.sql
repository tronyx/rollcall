-- What packing one piece of a product costs, in the product's currency, and
-- the minutes of your time it takes. An order starts from them.
ALTER TABLE products ADD COLUMN packaging DECIMAL(12,2);
ALTER TABLE products ADD COLUMN labor_minutes DECIMAL(8,2);
-- Whether an order's costs and time still follow its products: until they're
-- set by hand. None on orders from before this, which stay as they are.
ALTER TABLE orders ADD COLUMN costs_from_products BOOLEAN;
