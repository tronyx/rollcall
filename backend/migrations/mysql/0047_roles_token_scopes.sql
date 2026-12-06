-- What an account may do: `admin` (everything), `member` (its own
-- inventory) or `viewer` (look, change nothing). `is_admin` stays for
-- older backups and API clients, and always says whether the role is admin.
ALTER TABLE users ADD COLUMN role VARCHAR(16) NOT NULL DEFAULT 'member'
    CHECK (role IN ('admin', 'member', 'viewer'));
UPDATE users SET role = 'admin' WHERE is_admin;

-- What an API token may do: `read` (look only), `write` (what a member
-- can do) or `full` (what its account can do). Tokens from before this
-- keep working as they did, so they are `full`; new ones say what they are.
ALTER TABLE api_tokens ADD COLUMN scope VARCHAR(16) NOT NULL DEFAULT 'full'
    CHECK (scope IN ('read', 'write', 'full'));
-- When the token stops working. NULL means never.
ALTER TABLE api_tokens ADD COLUMN expires_at DATETIME(6);
