-- A payment is a payment or a refund (money given back), both positive. They
-- are voided, never deleted: a voided one stays, struck through, with when and
-- who voided it. A kind left null (from an older backup) is a payment.
ALTER TABLE order_payments ADD COLUMN kind TEXT DEFAULT 'payment';
ALTER TABLE order_payments ADD COLUMN voided_at TIMESTAMPTZ;
ALTER TABLE order_payments ADD COLUMN voided_by UUID REFERENCES users (id) ON DELETE SET NULL;
