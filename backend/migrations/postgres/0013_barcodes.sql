-- Barcodes each account has confirmed: scanning the same box again fills
-- in the filament it was saved as. Codes are kept as 8 or 13 digits.
CREATE TABLE barcodes (
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code        TEXT NOT NULL CHECK (length(code) BETWEEN 8 AND 14),
    filament_id UUID NOT NULL REFERENCES filaments (id) ON DELETE CASCADE,
    updated_at  TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_id, code)
);
CREATE INDEX barcodes_filament_idx ON barcodes (filament_id);
