-- The model library: STL, 3MF, OBJ and STEP files you uploaded or that
-- Rollcall found in the library folder, grouped into models.
CREATE TABLE models (
    id            BLOB PRIMARY KEY,
    owner_id      BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name          TEXT NOT NULL CHECK (length(trim(name)) > 0),
    designer      TEXT,
    source_url    TEXT,
    license       TEXT,
    notes         TEXT,
    -- Another model this one belongs to (a part, a remix). No foreign key,
    -- so a backup restores in any order; a missing parent reads as none.
    parent_id     BLOB,
    -- A file in UPLOAD_DIR/models.
    thumbnail     TEXT,
    -- Where it came from in the library folder, for models a scan added.
    library_path  TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX models_owner_idx ON models (owner_id);

CREATE TABLE model_tags (
    model_id  BLOB NOT NULL REFERENCES models (id) ON DELETE CASCADE,
    tag       TEXT NOT NULL,
    PRIMARY KEY (model_id, tag)
);
CREATE INDEX model_tags_tag_idx ON model_tags (tag);

CREATE TABLE model_files (
    id             BLOB PRIMARY KEY,
    model_id       BLOB NOT NULL REFERENCES models (id) ON DELETE CASCADE,
    -- source 'upload': a file name in UPLOAD_DIR/models; 'library': a path
    -- inside the library folder.
    source         TEXT NOT NULL CHECK (source IN ('upload', 'library')),
    file_name      TEXT NOT NULL,
    original_name  TEXT NOT NULL,
    format         TEXT NOT NULL,
    size_bytes     INTEGER NOT NULL,
    sha256         TEXT NOT NULL,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
CREATE INDEX model_files_model_idx ON model_files (model_id);
CREATE INDEX model_files_sha_idx ON model_files (sha256);
