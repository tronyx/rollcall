-- The product option an order's item was sold from. The item keeps its own
-- name, SKU and price; this only says which product they came from.
ALTER TABLE order_items ADD COLUMN product_option_id BLOB REFERENCES product_options (id) ON DELETE SET NULL;
CREATE INDEX order_items_product_option_idx ON order_items (product_option_id);
