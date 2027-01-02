-- Some stores sell every color on one page, so several filaments of an
-- account can have the same product page.
ALTER TABLE filaments
    DROP INDEX filaments_source_url_uq,
    DROP COLUMN source_url_key;
