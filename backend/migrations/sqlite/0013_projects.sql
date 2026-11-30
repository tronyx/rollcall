-- Projects group prints, so you can see what one used and cost; a print
-- can also be marked failed, to see how much filament goes to waste.

CREATE TABLE projects (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    notes       TEXT,
    archived    BOOLEAN NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE UNIQUE INDEX projects_name_uq ON projects (owner_id, lower(name));

ALTER TABLE prints ADD COLUMN project_id BLOB REFERENCES projects (id) ON DELETE SET NULL;
ALTER TABLE prints ADD COLUMN outcome TEXT NOT NULL DEFAULT 'success'
    CHECK (outcome IN ('success', 'failed'));
CREATE INDEX prints_project_idx ON prints (project_id);
