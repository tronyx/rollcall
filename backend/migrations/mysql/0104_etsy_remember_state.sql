-- Etsy orders hold still. An order you delete is remembered by its Etsy
-- receipt, so reading that receipt again (the newest one always is) does
-- not bring it back. And each order keeps the last Etsy state it was
-- moved to (paid, shipped or cancelled): it moves on only when Etsy says
-- something new, so one you moved back from Shipped stays where you put
-- it. Empty, as for orders from before this, the state is taken from the
-- order's status.
CREATE TABLE etsy_deleted_receipts (
    owner_id   BINARY(16) NOT NULL,
    receipt_id VARCHAR(200) NOT NULL,
    deleted_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (owner_id, receipt_id),
    CONSTRAINT etsy_deleted_receipts_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
);
ALTER TABLE orders ADD COLUMN etsy_state VARCHAR(20);
