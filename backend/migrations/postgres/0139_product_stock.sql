-- Pieces made and not sold yet, by product option: what a print made beyond
-- its orders (print_id set, so an order that takes them pays their share of
-- it), or pieces counted by hand. discarded is how many of a print's were
-- taken off the count since, so they aren't offered again.
CREATE TABLE product_stock (
    id           UUID PRIMARY KEY,
    option_id    UUID NOT NULL REFERENCES product_options (id) ON DELETE CASCADE,
    print_id     UUID REFERENCES prints (id) ON DELETE SET NULL,
    pieces       INTEGER NOT NULL CHECK (pieces >= 0),
    discarded    INTEGER NOT NULL DEFAULT 0 CHECK (discarded >= 0),
    created_at   TIMESTAMPTZ NOT NULL
);
CREATE INDEX product_stock_option_idx ON product_stock (option_id);
CREATE INDEX product_stock_print_idx ON product_stock (print_id);

-- The stock an order's item took, to put it back: from a print, then counted
-- toward the item in order_item_prints, or by hand, then in its
-- printed_by_hand.
CREATE TABLE order_item_stock (
    id           UUID PRIMARY KEY,
    item_id      UUID NOT NULL REFERENCES order_items (id) ON DELETE CASCADE,
    option_id    UUID NOT NULL REFERENCES product_options (id) ON DELETE CASCADE,
    print_id     UUID REFERENCES prints (id) ON DELETE CASCADE,
    pieces       INTEGER NOT NULL CHECK (pieces > 0)
);
CREATE INDEX order_item_stock_item_idx ON order_item_stock (item_id);
CREATE INDEX order_item_stock_option_idx ON order_item_stock (option_id);
CREATE INDEX order_item_stock_print_idx ON order_item_stock (print_id);
