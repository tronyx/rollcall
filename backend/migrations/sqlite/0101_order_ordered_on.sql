-- The day an order was placed, which its sales month, tax year and
-- invoice go by. An order from Etsy has its receipt's day, which can be
-- weeks before the day it came into Rollcall; others have the day they
-- were made, unless you change it. Earlier orders get the day they were
-- made, in UTC. It stays nullable so a backup from before it restores;
-- the restore then fills it in the same way.
ALTER TABLE orders ADD COLUMN ordered_on TEXT;
UPDATE orders SET ordered_on = substr(created_at, 1, 10);
