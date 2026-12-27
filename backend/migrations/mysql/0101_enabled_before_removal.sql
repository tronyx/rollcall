-- Whether a printer's connection was on when its helper was removed. The
-- removal turns the connection off, so `enabled` no longer says. The form
-- ticks Connected from this when it asks how the printer is reached now.
-- The save that chooses a way clears it, with `helper_removed`.
ALTER TABLE printer_connections
    ADD COLUMN enabled_before_removal BOOLEAN NOT NULL DEFAULT FALSE;
