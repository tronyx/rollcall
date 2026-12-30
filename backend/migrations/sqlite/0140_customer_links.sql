-- Links a customer opens their quote with, to accept it: off until an
-- admin turns them on.
ALTER TABLE app_settings ADD COLUMN customer_links BOOLEAN NOT NULL DEFAULT 0;
-- `token_hash` is the SHA-256 of the link's secret; null once it was
-- cancelled, or after a restore. `shown` is what the quote said when the
-- link was made, as JSON, and `document_id` its PDF.
CREATE TABLE quote_links (
    id            BLOB PRIMARY KEY,
    order_id      BLOB NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    token_hash    BLOB UNIQUE,
    document_id   BLOB REFERENCES order_documents (id) ON DELETE SET NULL,
    shown         TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    expires_at    TEXT NOT NULL,
    cancelled_at  TEXT,
    accepted_at   TEXT,
    accepted_name TEXT
);
CREATE INDEX quote_links_order_idx ON quote_links (order_id);
