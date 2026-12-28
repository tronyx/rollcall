-- Orders are never deleted: one that's done with is archived, which hides it
-- from the lists until it's unarchived. Each shop also counts the order
-- numbers it has given out, so none is given out twice, even when an order's
-- row is gone (from a restore of an older backup, say).
ALTER TABLE orders ADD COLUMN archived_at DATETIME(6);
CREATE TABLE order_numbers (
    owner_id    BINARY(16) PRIMARY KEY,
    last_number INT NOT NULL,
    CONSTRAINT order_numbers_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
);
INSERT INTO order_numbers (owner_id, last_number)
SELECT owner_id, max(number) FROM orders GROUP BY owner_id;
