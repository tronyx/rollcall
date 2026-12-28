-- A customer with orders is archived, not deleted, so their orders keep them;
-- so is an address an order ships to. Archived, they're left out of the
-- lists and pickers until they're unarchived.
ALTER TABLE customers ADD COLUMN archived_at TIMESTAMPTZ;
ALTER TABLE customer_addresses ADD COLUMN archived_at TIMESTAMPTZ;
