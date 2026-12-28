-- A payment is a payment or a refund (money given back), both positive. They
-- are voided, never deleted: a voided one stays, struck through, with when and
-- who voided it. A kind left null (from an older backup) is a payment.
ALTER TABLE order_payments ADD COLUMN kind VARCHAR(10) DEFAULT 'payment';
ALTER TABLE order_payments ADD COLUMN voided_at DATETIME(6);
ALTER TABLE order_payments ADD COLUMN voided_by BINARY(16);
ALTER TABLE order_payments ADD CONSTRAINT order_payments_voided_by_fk FOREIGN KEY (voided_by) REFERENCES users (id) ON DELETE SET NULL;
