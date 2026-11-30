-- AI assistants (over MCP) may change things only when the account says so.
ALTER TABLE user_settings ADD COLUMN mcp_write BOOLEAN NOT NULL DEFAULT false;
