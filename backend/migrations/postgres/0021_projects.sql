-- Projects group prints, so you can see what one used and cost; a print
-- can also be marked failed, to see how much filament goes to waste.

CREATE TABLE projects (
    id          UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    notes       TEXT,
    archived    BOOLEAN NOT NULL DEFAULT false,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX projects_name_uq ON projects (owner_id, lower(name));

ALTER TABLE prints
    ADD COLUMN project_id UUID REFERENCES projects (id) ON DELETE SET NULL,
    ADD COLUMN outcome TEXT NOT NULL DEFAULT 'success'
        CONSTRAINT prints_outcome_ck CHECK (outcome IN ('success', 'failed'));
CREATE INDEX prints_project_idx ON prints (project_id);
