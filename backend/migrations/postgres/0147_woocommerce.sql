-- WooCommerce: the store an account reads its orders from, and how far they
-- have been read. The key's secret is kept like other saved secrets
-- (encrypted with SECRET_KEY when it is set).
CREATE TABLE woo_accounts (
    owner_id         UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    store_url        VARCHAR(500) NOT NULL,
    store_name       VARCHAR(200),
    consumer_key     VARCHAR(100) NOT NULL,
    consumer_secret  TEXT,
    auto_sync        BOOLEAN NOT NULL DEFAULT true,
    synced_until     TIMESTAMPTZ,
    synced_at        TIMESTAMPTZ,
    last_error       TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- Which store's order one came from, as "store/number": two stores can both
-- have an order 123. Its state there is kept in etsy_state, as Etsy's is.
ALTER TABLE orders ADD COLUMN store_ref VARCHAR(60);
CREATE INDEX orders_store_ref_idx ON orders (owner_id, store_ref);
