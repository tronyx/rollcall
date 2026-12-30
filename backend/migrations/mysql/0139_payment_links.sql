-- Where a customer pays this way online, on invoices with a QR code. It may
-- hold {amount} and {currency}. Nullable, so an older backup restores.
ALTER TABLE payment_methods ADD COLUMN link TEXT;
