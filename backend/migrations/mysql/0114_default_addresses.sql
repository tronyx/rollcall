-- One of a customer's addresses ships by default and one bills by default.
-- Until one is chosen (and in older backups) the oldest is the default, so
-- nothing needs filling in here. Left null in older backups, it reads as
-- false.
ALTER TABLE customer_addresses ADD COLUMN ships_default BOOLEAN DEFAULT FALSE;
ALTER TABLE customer_addresses ADD COLUMN bills_default BOOLEAN DEFAULT FALSE;
-- The country as its two-letter code, shown by its name. Common spellings
-- already typed get theirs; anything else keeps its text without a code.
ALTER TABLE customer_addresses ADD COLUMN country_code VARCHAR(2);
UPDATE customer_addresses SET country_code = 'US'
WHERE upper(trim(country)) IN ('US', 'USA', 'U.S.', 'U.S.A.', 'UNITED STATES', 'UNITED STATES OF AMERICA');
UPDATE customer_addresses SET country_code = 'CA' WHERE upper(trim(country)) IN ('CA', 'CANADA');
UPDATE customer_addresses SET country_code = 'GB'
WHERE upper(trim(country)) IN ('GB', 'UK', 'U.K.', 'UNITED KINGDOM', 'GREAT BRITAIN', 'ENGLAND', 'SCOTLAND', 'WALES', 'NORTHERN IRELAND');
UPDATE customer_addresses SET country_code = 'AU' WHERE upper(trim(country)) IN ('AU', 'AUSTRALIA');
UPDATE customer_addresses SET country_code = 'NZ' WHERE upper(trim(country)) IN ('NZ', 'NEW ZEALAND');
UPDATE customer_addresses SET country_code = 'IE' WHERE upper(trim(country)) IN ('IE', 'IRELAND');
UPDATE customer_addresses SET country_code = 'DE' WHERE upper(trim(country)) IN ('DE', 'GERMANY', 'DEUTSCHLAND');
UPDATE customer_addresses SET country_code = 'FR' WHERE upper(trim(country)) IN ('FR', 'FRANCE');
UPDATE customer_addresses SET country_code = 'NL' WHERE upper(trim(country)) IN ('NL', 'NETHERLANDS', 'THE NETHERLANDS', 'HOLLAND');
