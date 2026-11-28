-- Saved codes can be any code printed on a box (a Code 128 label, a maker's
-- article number), not just UPC and EAN numbers, so up to 64 characters.
-- SQLite can't change a check, so the table is made again.
CREATE TABLE barcodes_old AS SELECT owner_id, code, filament_id, updated_at FROM barcodes;
DROP TABLE barcodes;
CREATE TABLE barcodes (
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code        TEXT NOT NULL CHECK (length(code) BETWEEN 1 AND 64),
    filament_id BLOB NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (owner_id, code)
);
CREATE INDEX barcodes_filament_idx ON barcodes (filament_id);
INSERT INTO barcodes (owner_id, code, filament_id, updated_at)
    SELECT owner_id, code, filament_id, updated_at FROM barcodes_old;
DROP TABLE barcodes_old;
