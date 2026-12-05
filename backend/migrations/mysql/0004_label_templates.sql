-- Label designs each account saves on the labels page. The design is JSON
-- the web interface reads; the server only keeps it.
CREATE TABLE label_templates (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    -- The default collation ignores case, so the unique key does too.
    name        VARCHAR(60) NOT NULL CHECK (char_length(trim(name)) BETWEEN 1 AND 60),
    design      TEXT NOT NULL,
    created_at  DATETIME(6) NOT NULL,
    updated_at  DATETIME(6) NOT NULL,
    UNIQUE KEY label_templates_name_uq (owner_id, name),
    CONSTRAINT label_templates_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
