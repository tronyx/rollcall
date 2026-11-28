-- Label designs each account saves on the labels page. The design is JSON
-- the web interface reads; the server only keeps it.
CREATE TABLE label_templates (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 60),
    design      TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE UNIQUE INDEX label_templates_name_uq ON label_templates (owner_id, lower(name));
