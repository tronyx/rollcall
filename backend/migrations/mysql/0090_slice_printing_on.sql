-- The printer a waiting slice is printing on: set when a connected printer
-- starts the job it matches, so a new slice of the same name sliced while
-- it prints doesn't replace it, and the job takes it when it ends. Blank
-- while it waits.
ALTER TABLE prints ADD COLUMN printing_on BINARY(16) NULL,
    ADD CONSTRAINT prints_printing_on_fk FOREIGN KEY (printing_on) REFERENCES printers (id) ON DELETE SET NULL;
