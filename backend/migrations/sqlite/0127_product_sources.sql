-- What a listing sold elsewhere is here: the product option picked for one
-- listing and its options, as order_items.source_item has them, so its next
-- orders are sold from that product by themselves.
CREATE TABLE product_sources (
    owner_id         BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    source_item      TEXT NOT NULL,
    option_id        BLOB NOT NULL REFERENCES product_options (id) ON DELETE CASCADE,
    PRIMARY KEY (owner_id, source_item)
);
CREATE INDEX product_sources_option_idx ON product_sources (option_id);
