-- Background jobs: work that takes longer than a request should (a library
-- scan, a backup, checking a backup), started by an account and followed
-- from the page. A job still `running` when Rollcall starts was cut off and
-- becomes `interrupted`.
CREATE TABLE jobs (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    kind        VARCHAR(40) NOT NULL,
    state       VARCHAR(20) NOT NULL DEFAULT 'running'
        CHECK (state IN ('running', 'done', 'failed', 'cancelled', 'interrupted')),
    -- How far along it is: `done` of `total` steps, and what it's doing.
    done        BIGINT NOT NULL DEFAULT 0,
    total       BIGINT NOT NULL DEFAULT 0,
    message     TEXT,
    -- What it made, as JSON, once it's done; why it failed otherwise.
    result      MEDIUMTEXT,
    error       TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    finished_at DATETIME(6),
    KEY jobs_owner_idx (owner_id, created_at),
    CONSTRAINT jobs_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
