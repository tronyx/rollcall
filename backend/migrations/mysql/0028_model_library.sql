-- The model library: STL, 3MF, OBJ and STEP files you uploaded or that
-- Rollcall found in the library folder, grouped into models.
CREATE TABLE models (
    id            BINARY(16) PRIMARY KEY,
    owner_id      BINARY(16) NOT NULL,
    name          VARCHAR(300) NOT NULL CHECK (length(trim(name)) > 0),
    designer      VARCHAR(200),
    source_url    TEXT,
    license       VARCHAR(100),
    notes         TEXT,
    -- Another model this one belongs to (a part, a remix). No foreign key,
    -- so a backup restores in any order; a missing parent reads as none.
    parent_id     BINARY(16),
    -- A file in UPLOAD_DIR/models.
    thumbnail     VARCHAR(100),
    -- Where it came from in the library folder, for models a scan added.
    library_path  TEXT,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY models_owner_idx (owner_id),
    CONSTRAINT models_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE model_tags (
    model_id  BINARY(16) NOT NULL,
    tag       VARCHAR(60) NOT NULL,
    PRIMARY KEY (model_id, tag),
    KEY model_tags_tag_idx (tag),
    CONSTRAINT model_tags_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE model_files (
    id             BINARY(16) PRIMARY KEY,
    model_id       BINARY(16) NOT NULL,
    -- source 'upload': a file name in UPLOAD_DIR/models; 'library': a path
    -- inside the library folder.
    source         VARCHAR(10) NOT NULL CHECK (source IN ('upload', 'library')),
    file_name      TEXT NOT NULL,
    original_name  TEXT NOT NULL,
    format         VARCHAR(10) NOT NULL,
    size_bytes     BIGINT NOT NULL,
    sha256         VARCHAR(64) NOT NULL,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY model_files_model_idx (model_id),
    KEY model_files_sha_idx (sha256),
    CONSTRAINT model_files_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
