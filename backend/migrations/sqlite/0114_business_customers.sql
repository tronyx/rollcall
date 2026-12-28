-- A customer is a person or a business. A business has its name in
-- company, and name is who to deal with there (the business's name again
-- when there's no one in particular). Lists, orders and invoices lead with
-- the business; emails greet the person. Null (an older backup) is a person.
ALTER TABLE customers ADD COLUMN kind TEXT DEFAULT 'person';
ALTER TABLE customers ADD COLUMN company TEXT;
