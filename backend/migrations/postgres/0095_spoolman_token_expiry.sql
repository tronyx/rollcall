-- A Spoolman address can stop working on a day set when it's made, like an
-- API token. Null, as for every address made before, means never.
ALTER TABLE spoolman_tokens ADD COLUMN expires_at TIMESTAMPTZ;
