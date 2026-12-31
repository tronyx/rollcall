-- What Etsy keeps of a sale besides its card processing fee, as you typed
-- it: a percent of the order before tax, and an amount for each item sold.
ALTER TABLE etsy_accounts ADD COLUMN fee_pct DECIMAL(6,3);
ALTER TABLE etsy_accounts ADD COLUMN fee_item DECIMAL(12,2);
-- What those come to on an order whose processing fee is still to be read
-- from Etsy; empty once it has been, and on orders from before this.
ALTER TABLE orders ADD COLUMN etsy_fee_rest DECIMAL(12,2);
-- The fee last put on its payment from Etsy: another one there was typed by
-- hand, and stays.
ALTER TABLE orders ADD COLUMN etsy_fee DECIMAL(12,2);
