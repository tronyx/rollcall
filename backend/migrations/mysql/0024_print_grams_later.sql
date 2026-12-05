-- A print a printer reported whose file it couldn't read is logged with the
-- slots it used and no grams yet: you enter them on the Prints page.

ALTER TABLE print_slots MODIFY grams DECIMAL(8,2) NULL;
