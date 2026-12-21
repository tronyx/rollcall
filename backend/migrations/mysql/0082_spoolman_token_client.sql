-- Which printer or app a Spoolman address was made for (klipper,
-- snapmaker_u1, spoolpainter, spoolsense or other), for its setup steps.
-- Null for addresses made before it was asked.
ALTER TABLE spoolman_tokens ADD COLUMN client VARCHAR(32) NULL;
