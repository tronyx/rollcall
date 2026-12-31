-- A customer's tax: taxable (the usual), exempt (a resale or other
-- certificate, for one region until a date) or reverse_charge (a business
-- elsewhere that accounts for the VAT itself), and their tax ID. An exempt
-- customer's orders are suggested no tax, with the reason. Null (an older
-- backup) is taxable.
ALTER TABLE customers ADD COLUMN tax_status VARCHAR(20) DEFAULT 'taxable';
ALTER TABLE customers ADD COLUMN exempt_reason VARCHAR(20);
ALTER TABLE customers ADD COLUMN exempt_region VARCHAR(200);
ALTER TABLE customers ADD COLUMN exempt_certificate VARCHAR(200);
ALTER TABLE customers ADD COLUMN exempt_until DATE;
ALTER TABLE customers ADD COLUMN tax_id VARCHAR(200);
