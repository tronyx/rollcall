-- Etsy: an account's own Etsy app (its keystring and shared secret), the
-- shop it is signed in to, and how far its orders have been read. The
-- secret and the tokens are kept like other saved secrets (encrypted with
-- SECRET_KEY when it is set).
CREATE TABLE etsy_accounts (
    owner_id          BLOB PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    keystring         TEXT NOT NULL,
    shared_secret     TEXT,
    access_token      TEXT,
    refresh_token     TEXT,
    token_expires_at  TEXT,
    shop_id           TEXT,
    shop_name         TEXT,
    auto_sync         BOOLEAN NOT NULL DEFAULT 1,
    synced_until      TEXT,
    synced_at         TEXT,
    last_error        TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);

-- The Etsy buyer a customer came from, so their next order finds them.
ALTER TABLE customers ADD COLUMN etsy_buyer_id TEXT;
CREATE INDEX customers_etsy_buyer_idx ON customers (owner_id, etsy_buyer_id);
-- Finding the order an Etsy receipt became.
CREATE INDEX orders_external_ref_idx ON orders (owner_id, external_ref);
