-- Set when the helper a printer's connection went through is removed. The
-- connection is turned off then and names no helper, which is also what a
-- connection from Rollcall itself looks like. This keeps the two apart: the
-- connection can't be turned on again until a save says how the printer is
-- reached now, through another helper or from Rollcall itself. That save
-- clears it.
ALTER TABLE printer_connections
    ADD COLUMN helper_removed BOOLEAN NOT NULL DEFAULT FALSE;
