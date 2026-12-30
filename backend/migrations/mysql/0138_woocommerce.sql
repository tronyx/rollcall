-- WooCommerce: the store an account reads its orders from, and how far they
-- have been read. The key's secret is kept like other saved secrets
-- (encrypted with SECRET_KEY when it is set).
CREATE TABLE woo_accounts (
    owner_id         BINARY(16) PRIMARY KEY,
    store_url        VARCHAR(500) NOT NULL,
    store_name       VARCHAR(200),
    consumer_key     VARCHAR(100) NOT NULL,
    consumer_secret  TEXT,
    auto_sync        BOOLEAN NOT NULL DEFAULT true,
    synced_until     DATETIME(6),
    synced_at        DATETIME(6),
    last_error       TEXT,
    created_at       DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT woo_accounts_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
-- Which store's order one came from, as "store/number": two stores can both
-- have an order 123. Its state there is kept in etsy_state, as Etsy's is.
ALTER TABLE orders ADD COLUMN store_ref VARCHAR(60);
CREATE INDEX orders_store_ref_idx ON orders (owner_id, store_ref);
