-- Background jobs: work that takes longer than a request should (a library
-- scan, a backup, checking a backup), started by an account and followed
-- from the page. A job still `running` when Rollcall starts was cut off and
-- becomes `interrupted`.
CREATE TABLE jobs (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    state       TEXT NOT NULL DEFAULT 'running'
        CHECK (state IN ('running', 'done', 'failed', 'cancelled', 'interrupted')),
    -- How far along it is: `done` of `total` steps, and what it's doing.
    done        INTEGER NOT NULL DEFAULT 0,
    total       INTEGER NOT NULL DEFAULT 0,
    message     TEXT,
    -- What it made, as JSON, once it's done; why it failed otherwise.
    result      TEXT,
    error       TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    finished_at TEXT
);
CREATE INDEX jobs_owner_idx ON jobs (owner_id, created_at DESC);
