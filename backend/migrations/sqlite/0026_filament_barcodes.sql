-- Barcodes (UPC, EAN, or any code on a box) you've linked to a filament,
-- so scanning one finds its spools.
CREATE TABLE filament_barcodes (
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code        TEXT NOT NULL,
    filament_id BLOB NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (owner_id, code)
);
CREATE INDEX filament_barcodes_filament_idx ON filament_barcodes (filament_id);
