-- Etsy orders hold still. An order you delete is remembered by its Etsy
-- receipt, so reading that receipt again (the newest one always is) does
-- not bring it back. And each order keeps the last Etsy state it was
-- moved to (paid, shipped or cancelled): it moves on only when Etsy says
-- something new, so one you moved back from Shipped stays where you put
-- it. Empty, as for orders from before this, the state is taken from the
-- order's status.
CREATE TABLE etsy_deleted_receipts (
    owner_id   BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    receipt_id TEXT NOT NULL,
    deleted_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (owner_id, receipt_id)
);
ALTER TABLE orders ADD COLUMN etsy_state TEXT;
