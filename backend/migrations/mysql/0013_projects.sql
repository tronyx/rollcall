-- Projects group prints, so you can see what one used and cost; a print
-- can also be marked failed, to see how much filament goes to waste.

CREATE TABLE projects (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    notes       TEXT,
    archived    BOOLEAN NOT NULL DEFAULT false,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY projects_name_uq (owner_id, name),
    CONSTRAINT projects_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

ALTER TABLE prints
    ADD COLUMN project_id BINARY(16),
    ADD COLUMN outcome VARCHAR(10) NOT NULL DEFAULT 'success' CHECK (outcome IN ('success', 'failed')),
    ADD KEY prints_project_idx (project_id),
    ADD CONSTRAINT prints_project_fk FOREIGN KEY (project_id) REFERENCES projects (id) ON DELETE SET NULL;
