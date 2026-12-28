-- A customer's tags: words of your own to group them by, such as "wholesale"
-- or "school". A tag is kept as first spelled; a customer has it once,
-- whatever the case, which Rollcall checks before writing.
CREATE TABLE customer_tags (
    owner_id    BINARY(16) NOT NULL,
    customer_id BINARY(16) NOT NULL,
    tag         VARCHAR(40) NOT NULL,
    PRIMARY KEY (customer_id, tag),
    KEY customer_tags_owner_idx (owner_id, tag),
    CONSTRAINT customer_tags_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT customer_tags_customer_fk FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE
);
