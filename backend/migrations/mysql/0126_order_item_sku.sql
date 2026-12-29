-- An item's SKU, your own code for what was sold. Etsy's was kept in the
-- item's notes until now, so it moves out of them. `source_item` is the
-- listing and options an item was sold as where it came from, such as
-- "1234|color: blue", to know it again.
ALTER TABLE order_items ADD COLUMN sku VARCHAR(100);
ALTER TABLE order_items ADD COLUMN source_item VARCHAR(500);
UPDATE order_items SET sku = trim(substr(notes, 5)), notes = NULL
WHERE sku IS NULL AND notes LIKE 'SKU %' AND char_length(notes) <= 104
  AND order_id IN (SELECT id FROM orders WHERE source = 'Etsy' AND external_ref IS NOT NULL);
