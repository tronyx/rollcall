-- Browsers each account has signed in on, by the SHA-256 of a random
-- token kept in a cookie there. A sign-in from one isn't held up by the
-- per-username limit on failed sign-ins, which is counted in memory: after
-- a restart, someone who knows a username still can't lock its owner out.
CREATE TABLE known_devices (
    token_hash      VARBINARY(32) PRIMARY KEY,
    user_id         BINARY(16) NOT NULL,
    created_at      DATETIME(6) NOT NULL,
    last_used_at    DATETIME(6) NOT NULL,
    KEY known_devices_user_idx (user_id),
    CONSTRAINT known_devices_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
