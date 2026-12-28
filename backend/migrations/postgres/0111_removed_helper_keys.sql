-- The keys of helpers that were removed, as the SHA-256 kept in
-- helpers.key_hash. Removing a helper revokes its key, perhaps because it
-- leaked, but a backup made before the removal still holds the helper and
-- its key. A restore drops any helper whose key is here, the way removing
-- it does. Backups leave this table out and a restore keeps it, so a
-- restore can't forget a removal.
CREATE TABLE removed_helper_keys (
    key_hash   BYTEA PRIMARY KEY,
    removed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
