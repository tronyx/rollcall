-- WooCommerce: the store an account reads its orders from, and how far they
-- have been read. The key's secret is kept like other saved secrets
-- (encrypted with SECRET_KEY when it is set).
CREATE TABLE woo_accounts (
    owner_id         BLOB PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    store_url        TEXT NOT NULL,
    store_name       TEXT,
    consumer_key     TEXT NOT NULL,
    consumer_secret  TEXT,
    auto_sync        BOOLEAN NOT NULL DEFAULT 1,
    synced_until     TEXT,
    synced_at        TEXT,
    last_error       TEXT,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
-- Which store's order one came from, as "store/number": two stores can both
-- have an order 123. Its state there is kept in etsy_state, as Etsy's is.
ALTER TABLE orders ADD COLUMN store_ref TEXT;
CREATE INDEX orders_store_ref_idx ON orders (owner_id, store_ref);
