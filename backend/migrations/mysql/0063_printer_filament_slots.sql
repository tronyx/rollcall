-- How many filament slots a printer has (an AMS's four, an MMU's five), for
-- loading spools into a printer Rollcall isn't connected to. A connected
-- printer reports its own; left empty, it's one for each tool.
ALTER TABLE printers ADD COLUMN filament_slots INTEGER CHECK (filament_slots BETWEEN 1 AND 32);
