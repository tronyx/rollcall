-- Etsy: an account's own Etsy app (its keystring and shared secret), the
-- shop it is signed in to, and how far its orders have been read. The
-- secret and the tokens are kept like other saved secrets (encrypted with
-- SECRET_KEY when it is set).
CREATE TABLE etsy_accounts (
    owner_id          BINARY(16) PRIMARY KEY,
    keystring         VARCHAR(100) NOT NULL,
    shared_secret     TEXT,
    access_token      TEXT,
    refresh_token     TEXT,
    token_expires_at  DATETIME(6),
    shop_id           VARCHAR(30),
    shop_name         VARCHAR(200),
    auto_sync         BOOLEAN NOT NULL DEFAULT true,
    synced_until      DATETIME(6),
    synced_at         DATETIME(6),
    last_error        TEXT,
    created_at        DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT etsy_accounts_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- The Etsy buyer a customer came from, so their next order finds them.
ALTER TABLE customers ADD COLUMN etsy_buyer_id VARCHAR(30);
CREATE INDEX customers_etsy_buyer_idx ON customers (owner_id, etsy_buyer_id);
-- Finding the order an Etsy receipt became.
CREATE INDEX orders_external_ref_idx ON orders (owner_id, external_ref);
