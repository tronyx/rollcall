-- Saved codes can be any code printed on a box (a Code 128 label, a maker's
-- article number), not just UPC and EAN numbers, so up to 64 characters.
-- MySQL and MariaDB name the old check differently, so the table is made again.
CREATE TABLE barcodes_old AS SELECT owner_id, code, filament_id, updated_at FROM barcodes;
DROP TABLE barcodes;
CREATE TABLE barcodes (
    owner_id    BINARY(16) NOT NULL,
    code        VARCHAR(64) NOT NULL CHECK (char_length(code) BETWEEN 1 AND 64),
    filament_id BINARY(16) NOT NULL,
    updated_at  DATETIME(6) NOT NULL,
    PRIMARY KEY (owner_id, code),
    KEY barcodes_filament_idx (filament_id),
    CONSTRAINT barcodes_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT barcodes_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
INSERT INTO barcodes (owner_id, code, filament_id, updated_at)
    SELECT owner_id, code, filament_id, updated_at FROM barcodes_old;
DROP TABLE barcodes_old;
