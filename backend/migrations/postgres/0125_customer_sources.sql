-- Where a customer came from, and their id there: an Etsy buyer's id, so their
-- next order finds them. A customer can have several (two Etsy buyers
-- merged into one), and an id belongs to one customer. It takes over from
-- customers.etsy_buyer_id, which is copied here and no longer used.
CREATE TABLE customer_sources (
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    source      VARCHAR(30) NOT NULL,
    external_id VARCHAR(100) NOT NULL,
    customer_id UUID NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
    PRIMARY KEY (owner_id, source, external_id)
);
CREATE INDEX customer_sources_customer_idx ON customer_sources (customer_id);
INSERT INTO customer_sources (owner_id, source, external_id, customer_id)
SELECT DISTINCT ON (owner_id, etsy_buyer_id) owner_id, 'etsy', etsy_buyer_id, id FROM customers
WHERE etsy_buyer_id IS NOT NULL ORDER BY owner_id, etsy_buyer_id, created_at;

-- Two customers said not to be the same person, so neither is offered as
-- the other's duplicate again. Each pair is kept once, the smaller id first.
CREATE TABLE customer_not_same (
    owner_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    a        UUID NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
    b        UUID NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
    PRIMARY KEY (a, b)
);
CREATE INDEX customer_not_same_b_idx ON customer_not_same (b);
