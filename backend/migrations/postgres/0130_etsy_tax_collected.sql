-- Etsy collects the sales tax on its US sales, so an Etsy order's tax there
-- is not the shop's to pay. Elsewhere it may or may not have: not known.
-- Orders the importer brought in before it said so are marked the same way.
UPDATE orders SET tax_collected_by = CASE
    WHEN upper(trim((SELECT a.country_code FROM customer_addresses a
                     WHERE a.id = orders.address_id))) = 'US' THEN 'marketplace'
    ELSE 'unknown' END
WHERE source = 'Etsy' AND external_ref IS NOT NULL AND tax > 0
  AND tax_collected_by = 'seller';
