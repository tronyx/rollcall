-- A customer's tags: words of your own to group them by, such as "wholesale"
-- or "school". A tag is kept as first spelled; a customer has it once,
-- whatever the case, which Rollcall checks before writing.
CREATE TABLE customer_tags (
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    customer_id UUID NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
    tag         VARCHAR(40) NOT NULL,
    PRIMARY KEY (customer_id, tag)
);
CREATE INDEX customer_tags_owner_idx ON customer_tags (owner_id, tag);
