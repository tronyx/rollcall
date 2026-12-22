-- Browsers each account has signed in on, by the SHA-256 of a random
-- token kept in a cookie there. A sign-in from one isn't held up by the
-- per-username limit on failed sign-ins, which is counted in memory: after
-- a restart, someone who knows a username still can't lock its owner out.
CREATE TABLE known_devices (
    token_hash      BYTEA PRIMARY KEY,
    user_id         UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at      TIMESTAMPTZ NOT NULL,
    last_used_at    TIMESTAMPTZ NOT NULL
);
CREATE INDEX known_devices_user_idx ON known_devices (user_id);
