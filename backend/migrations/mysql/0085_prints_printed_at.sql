-- When a print was printed (it finished, or a waiting slice was made), as a
-- column the Prints page's newest-first order can use an index for, rather
-- than sorting all of an account's prints on each page. The database
-- works it out, so every way a print is written keeps it right.
ALTER TABLE prints
    ADD COLUMN printed_at DATETIME(6) AS (coalesce(finished_at, created_at)) STORED,
    ADD KEY prints_owner_printed_idx (owner_id, printed_at, id);
