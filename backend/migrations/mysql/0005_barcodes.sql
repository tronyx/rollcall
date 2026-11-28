-- Barcodes each account has confirmed: scanning the same box again fills
-- in the filament it was saved as. Codes are kept as 8 or 13 digits.
CREATE TABLE barcodes (
    owner_id    BINARY(16) NOT NULL,
    code        VARCHAR(14) NOT NULL CHECK (char_length(code) BETWEEN 8 AND 14),
    filament_id BINARY(16) NOT NULL,
    updated_at  DATETIME(6) NOT NULL,
    PRIMARY KEY (owner_id, code),
    KEY barcodes_filament_idx (filament_id),
    CONSTRAINT barcodes_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT barcodes_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
