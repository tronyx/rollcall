-- Deleting an address, model or filament sets these to NULL: without an
-- index that reads every order or order item. (A new order status here is
-- a DROP and ADD of orders_status_ck, as 0067 did.)
CREATE INDEX orders_address_idx ON orders (address_id);
CREATE INDEX order_items_model_idx ON order_items (model_id);
CREATE INDEX order_items_filament_idx ON order_items (filament_id);
