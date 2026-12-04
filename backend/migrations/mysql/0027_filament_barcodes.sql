-- Barcodes (UPC, EAN, or any code on a box) you've linked to a filament,
-- so scanning one finds its spools.
CREATE TABLE filament_barcodes (
    owner_id    BINARY(16) NOT NULL,
    code        VARCHAR(64) NOT NULL,
    filament_id BINARY(16) NOT NULL,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (owner_id, code),
    KEY filament_barcodes_filament_idx (filament_id),
    CONSTRAINT filament_barcodes_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT filament_barcodes_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
