-- The key a Bambu Lab printer showed the first time Rollcall connected to
-- it, as the SHA-256 of its certificate's public key in lower-case hex.
-- Later connections go only to a printer that shows the same key. Null: not
-- learned yet, and the next connection learns it.
--
-- cert_seen is another key that the printer at this address showed since,
-- and Rollcall refused. It stays until the printer's owner trusts it, which
-- makes it the pin. Both are cleared when the connection's kind, address or
-- serial number changes.
ALTER TABLE printer_connections ADD COLUMN cert_pin TEXT;
ALTER TABLE printer_connections ADD COLUMN cert_seen TEXT;
