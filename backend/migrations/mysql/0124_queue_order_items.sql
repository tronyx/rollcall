-- A queue entry can be for order items: how many pieces of each it prints.
-- One entry can be for several orders' items of its model, so one run
-- serves them all. `pieces_each` is how many pieces one copy makes, so
-- copies are the pieces divided by it.
ALTER TABLE print_queue ADD COLUMN pieces_each INT NOT NULL DEFAULT 1
    CHECK (pieces_each BETWEEN 1 AND 1000);
CREATE TABLE print_queue_items (
    queue_id      BINARY(16) NOT NULL,
    order_item_id BINARY(16) NOT NULL,
    pieces        INT NOT NULL CHECK (pieces >= 1),
    PRIMARY KEY (queue_id, order_item_id),
    CONSTRAINT print_queue_items_queue_fk FOREIGN KEY (queue_id) REFERENCES print_queue (id) ON DELETE CASCADE,
    CONSTRAINT print_queue_items_item_fk FOREIGN KEY (order_item_id) REFERENCES order_items (id) ON DELETE CASCADE
);
CREATE INDEX print_queue_items_item_idx ON print_queue_items (order_item_id);
