-- What an account's invoices and quotes carry: the business's name, its
-- details (address, email, website), a logo as a data: URL of a small
-- image, and a note such as "Thank you for your business!". An order can
-- have a note of its own on its invoice instead.
ALTER TABLE user_settings ADD COLUMN invoice_business_name VARCHAR(200);
ALTER TABLE user_settings ADD COLUMN invoice_business_details TEXT;
ALTER TABLE user_settings ADD COLUMN invoice_logo MEDIUMTEXT;
ALTER TABLE user_settings ADD COLUMN invoice_note TEXT;
ALTER TABLE orders ADD COLUMN invoice_note TEXT;
