-- The product option an order's item was sold from. The item keeps its own
-- name, SKU and price; this only says which product they came from.
ALTER TABLE order_items ADD COLUMN product_option_id BINARY(16);
ALTER TABLE order_items ADD CONSTRAINT order_items_product_option_fk
    FOREIGN KEY (product_option_id) REFERENCES product_options (id) ON DELETE SET NULL;
