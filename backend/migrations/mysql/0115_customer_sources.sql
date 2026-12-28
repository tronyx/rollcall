-- Where a customer came from, and their id there: an Etsy buyer's id, so their
-- next order finds them. A customer can have several (two Etsy buyers
-- merged into one), and an id belongs to one customer. It takes over from
-- customers.etsy_buyer_id, which is copied here and no longer used.
CREATE TABLE customer_sources (
    owner_id    BINARY(16) NOT NULL,
    source      VARCHAR(30) NOT NULL,
    external_id VARCHAR(100) NOT NULL,
    customer_id BINARY(16) NOT NULL,
    PRIMARY KEY (owner_id, source, external_id),
    KEY customer_sources_customer_idx (customer_id),
    CONSTRAINT customer_sources_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT customer_sources_customer_fk FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
INSERT IGNORE INTO customer_sources (owner_id, source, external_id, customer_id)
SELECT owner_id, 'etsy', etsy_buyer_id, id FROM customers
WHERE etsy_buyer_id IS NOT NULL ORDER BY created_at;

-- Two customers said not to be the same person, so neither is offered as
-- the other's duplicate again. Each pair is kept once, the smaller id first.
CREATE TABLE customer_not_same (
    owner_id BINARY(16) NOT NULL,
    a        BINARY(16) NOT NULL,
    b        BINARY(16) NOT NULL,
    PRIMARY KEY (a, b),
    KEY customer_not_same_b_idx (b),
    CONSTRAINT customer_not_same_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT customer_not_same_a_fk FOREIGN KEY (a) REFERENCES customers (id) ON DELETE CASCADE,
    CONSTRAINT customer_not_same_b_fk FOREIGN KEY (b) REFERENCES customers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
