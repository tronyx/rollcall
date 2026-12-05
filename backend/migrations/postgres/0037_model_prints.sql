-- Prints of a model from the library, what a sliced 3MF says it takes,
-- and short-lived links a slicer opens a model file from.
ALTER TABLE prints ADD COLUMN model_id UUID REFERENCES models (id) ON DELETE SET NULL;
CREATE INDEX prints_model_idx ON prints (model_id);

-- JSON: the plates of a sliced 3MF, with grams, time and filaments; '[]'
-- when it has none. NULL until it's been read.
ALTER TABLE model_files ADD COLUMN print_info TEXT;

CREATE TABLE model_file_links (
    token_hash  BYTEA PRIMARY KEY,
    file_id     UUID NOT NULL REFERENCES model_files (id) ON DELETE CASCADE,
    expires_at  TIMESTAMPTZ NOT NULL
);
