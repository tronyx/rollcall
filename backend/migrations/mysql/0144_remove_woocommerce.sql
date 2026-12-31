-- Reading orders from a WooCommerce store was taken out before any release had
-- it. The saved store and its key go; the orders that came from it stay.
DROP TABLE woo_accounts;
DROP INDEX orders_store_ref_idx ON orders;
ALTER TABLE orders DROP COLUMN store_ref;
