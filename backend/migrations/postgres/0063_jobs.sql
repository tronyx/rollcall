-- Background jobs: work that takes longer than a request should (a library
-- scan, a backup, checking a backup), started by an account and followed
-- from the page. A job still `running` when Rollcall starts was cut off and
-- becomes `interrupted`.
CREATE TABLE jobs (
    id          UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    state       TEXT NOT NULL DEFAULT 'running'
        CONSTRAINT jobs_state_ck CHECK (state IN ('running', 'done', 'failed', 'cancelled', 'interrupted')),
    -- How far along it is: `done` of `total` steps, and what it's doing.
    done        BIGINT NOT NULL DEFAULT 0,
    total       BIGINT NOT NULL DEFAULT 0,
    message     TEXT,
    -- What it made, as JSON, once it's done; why it failed otherwise.
    result      TEXT,
    error       TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);
CREATE INDEX jobs_owner_idx ON jobs (owner_id, created_at DESC);
