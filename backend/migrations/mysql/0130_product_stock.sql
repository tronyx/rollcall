-- Pieces made and not sold yet, by product option: what a print made beyond
-- its orders (print_id set, so an order that takes them pays their share of
-- it), or pieces counted by hand. discarded is how many of a print's were
-- taken off the count since, so they aren't offered again.
CREATE TABLE product_stock (
    id           BINARY(16) PRIMARY KEY,
    option_id    BINARY(16) NOT NULL,
    print_id     BINARY(16),
    pieces       INT NOT NULL CHECK (pieces >= 0),
    discarded    INT NOT NULL DEFAULT 0 CHECK (discarded >= 0),
    created_at   DATETIME(6) NOT NULL,
    CONSTRAINT product_stock_option_fk FOREIGN KEY (option_id) REFERENCES product_options (id) ON DELETE CASCADE,
    CONSTRAINT product_stock_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

-- The stock an order's item took, to put it back: from a print, then counted
-- toward the item in order_item_prints, or by hand, then in its
-- printed_by_hand.
CREATE TABLE order_item_stock (
    id           BINARY(16) PRIMARY KEY,
    item_id      BINARY(16) NOT NULL,
    option_id    BINARY(16) NOT NULL,
    print_id     BINARY(16),
    pieces       INT NOT NULL CHECK (pieces > 0),
    CONSTRAINT order_item_stock_item_fk FOREIGN KEY (item_id) REFERENCES order_items (id) ON DELETE CASCADE,
    CONSTRAINT order_item_stock_option_fk FOREIGN KEY (option_id) REFERENCES product_options (id) ON DELETE CASCADE,
    CONSTRAINT order_item_stock_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
