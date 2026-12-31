-- Links a customer opens their quote with, to accept it: off until an
-- admin turns them on.
ALTER TABLE app_settings ADD COLUMN customer_links BOOLEAN NOT NULL DEFAULT false;
-- `token_hash` is the SHA-256 of the link's secret; null once it was
-- cancelled, or after a restore. `shown` is what the quote said when the
-- link was made, as JSON, and `document_id` its PDF.
CREATE TABLE quote_links (
    id            BINARY(16) PRIMARY KEY,
    order_id      BINARY(16) NOT NULL,
    token_hash    VARBINARY(32),
    document_id   BINARY(16),
    shown         MEDIUMTEXT NOT NULL,
    created_at    DATETIME(6) NOT NULL,
    expires_at    DATETIME(6) NOT NULL,
    cancelled_at  DATETIME(6),
    accepted_at   DATETIME(6),
    accepted_name TEXT,
    UNIQUE KEY quote_links_token_hash_key (token_hash),
    KEY quote_links_order_idx (order_id),
    CONSTRAINT quote_links_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE,
    CONSTRAINT quote_links_document_fk FOREIGN KEY (document_id) REFERENCES order_documents (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
