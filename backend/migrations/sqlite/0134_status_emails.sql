-- What the emails that tell a customer their order has shipped, or is ready
-- to pick up, start with.
ALTER TABLE user_settings ADD COLUMN shipped_email_subject TEXT;
ALTER TABLE user_settings ADD COLUMN shipped_email_message TEXT;
ALTER TABLE user_settings ADD COLUMN pickup_email_subject TEXT;
ALTER TABLE user_settings ADD COLUMN pickup_email_message TEXT;
