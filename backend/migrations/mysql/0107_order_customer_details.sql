-- A confirmed order keeps its customer's details as they were: name, email,
-- phone and the address it ships to, as JSON, with when they were copied.
-- Null on a quote, which shows the customer as they are now. Orders past
-- Quote already get today's details, so from now on they hold still.
ALTER TABLE orders ADD COLUMN customer_details MEDIUMTEXT;
UPDATE orders o
JOIN customers c ON c.id = o.customer_id
LEFT JOIN customer_addresses a ON a.id = o.address_id
SET o.customer_details = JSON_OBJECT(
        'name', c.name, 'email', c.email, 'phone', c.phone,
        'address', IF(a.id IS NULL, NULL, JSON_OBJECT('label', a.label, 'recipient', a.recipient, 'line1', a.line1, 'line2', a.line2, 'city', a.city, 'region', a.region, 'postal_code', a.postal_code, 'country', a.country)),
        'copied_at', DATE_FORMAT(UTC_TIMESTAMP(), '%Y-%m-%dT%H:%i:%sZ'))
WHERE o.status <> 'quote';
