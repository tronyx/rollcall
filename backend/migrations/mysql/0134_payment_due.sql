-- When an order is to be paid by, apart from when its work is due. It's
-- worked out as the order gets its invoice number, from how many days the
-- customer has to pay, or else the shop's usual; empty on orders from
-- before this.
ALTER TABLE orders ADD COLUMN payment_due_on DATE;
ALTER TABLE customers ADD COLUMN payment_days INT;
ALTER TABLE user_settings ADD COLUMN invoice_payment_days INT;
-- What a payment reminder starts with.
ALTER TABLE user_settings ADD COLUMN invoice_reminder_subject VARCHAR(300);
ALTER TABLE user_settings ADD COLUMN invoice_reminder_message TEXT;
