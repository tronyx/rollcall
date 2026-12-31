-- Stripe payment links were taken out before any release had them. The saved
-- key and the links made with it go; payments recorded from them stay.
DROP TABLE stripe_links;
DROP TABLE stripe_accounts;
