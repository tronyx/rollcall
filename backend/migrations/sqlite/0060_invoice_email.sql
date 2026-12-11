-- Emailing invoices and quotes to customers: where their replies go, and the
-- subject and message an email starts with ({number}, {customer},
-- {business}, {total} and {balance} are filled in).
ALTER TABLE user_settings ADD COLUMN invoice_reply_to TEXT;
ALTER TABLE user_settings ADD COLUMN invoice_email_subject TEXT;
ALTER TABLE user_settings ADD COLUMN invoice_email_message TEXT;
