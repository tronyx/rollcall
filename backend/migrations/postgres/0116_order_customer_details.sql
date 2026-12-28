-- A confirmed order keeps its customer's details as they were: name, email,
-- phone and the address it ships to, as JSON, with when they were copied.
-- Null on a quote, which shows the customer as they are now. Orders past
-- Quote already get today's details, so from now on they hold still.
ALTER TABLE orders ADD COLUMN customer_details TEXT;
UPDATE orders SET customer_details = (
    SELECT json_build_object(
        'name', c.name, 'email', c.email, 'phone', c.phone,
        'address', (SELECT json_build_object('label', a.label, 'recipient', a.recipient, 'line1', a.line1, 'line2', a.line2, 'city', a.city, 'region', a.region, 'postal_code', a.postal_code, 'country', a.country) FROM customer_addresses a WHERE a.id = orders.address_id),
        'copied_at', to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'))::text
    FROM customers c WHERE c.id = orders.customer_id)
WHERE status <> 'quote' AND customer_id IS NOT NULL;
