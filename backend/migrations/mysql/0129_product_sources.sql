-- What a listing sold elsewhere is here: the product option picked for one
-- listing and its options, as order_items.source_item has them, so its next
-- orders are sold from that product by themselves.
CREATE TABLE product_sources (
    owner_id         BINARY(16) NOT NULL,
    source_item      VARCHAR(500) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    option_id        BINARY(16) NOT NULL,
    PRIMARY KEY (owner_id, source_item),
    CONSTRAINT product_sources_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT product_sources_option_fk FOREIGN KEY (option_id) REFERENCES product_options (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
