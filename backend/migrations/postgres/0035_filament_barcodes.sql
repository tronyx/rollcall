-- Barcodes (UPC, EAN, or any code on a box) you've linked to a filament,
-- so scanning one finds its spools.
CREATE TABLE filament_barcodes (
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code        VARCHAR(64) NOT NULL,
    filament_id UUID NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (owner_id, code)
);
CREATE INDEX filament_barcodes_filament_idx ON filament_barcodes (filament_id);
