-- The last day a quote's prices hold. Kept on the order after it's
-- confirmed, though only a quote shows it.
ALTER TABLE orders ADD COLUMN valid_until DATE;
