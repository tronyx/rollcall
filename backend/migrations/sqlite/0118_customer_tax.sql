-- A customer's tax: taxable (the usual), exempt (a resale or other
-- certificate, for one region until a date) or reverse_charge (a business
-- elsewhere that accounts for the VAT itself), and their tax ID. An exempt
-- customer's orders are suggested no tax, with the reason. Null (an older
-- backup) is taxable.
ALTER TABLE customers ADD COLUMN tax_status TEXT DEFAULT 'taxable';
ALTER TABLE customers ADD COLUMN exempt_reason TEXT;
ALTER TABLE customers ADD COLUMN exempt_region TEXT;
ALTER TABLE customers ADD COLUMN exempt_certificate TEXT;
ALTER TABLE customers ADD COLUMN exempt_until TEXT;
ALTER TABLE customers ADD COLUMN tax_id TEXT;
