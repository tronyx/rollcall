-- Prints of a model from the library, what a sliced 3MF says it takes,
-- and short-lived links a slicer opens a model file from.
ALTER TABLE prints
    ADD COLUMN model_id BINARY(16),
    ADD KEY prints_model_idx (model_id),
    ADD CONSTRAINT prints_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE SET NULL;

-- JSON: the plates of a sliced 3MF, with grams, time and filaments; '[]'
-- when it has none. NULL until it's been read.
ALTER TABLE model_files ADD COLUMN print_info TEXT;

CREATE TABLE model_file_links (
    token_hash  VARBINARY(32) PRIMARY KEY,
    file_id     BINARY(16) NOT NULL,
    expires_at  DATETIME(6) NOT NULL,
    CONSTRAINT model_file_links_file_fk FOREIGN KEY (file_id) REFERENCES model_files (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
