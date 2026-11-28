-- Saved codes can be any code printed on a box (a Code 128 label, a maker's
-- article number), not just UPC and EAN numbers, so up to 64 characters.
ALTER TABLE barcodes DROP CONSTRAINT barcodes_code_check;
ALTER TABLE barcodes ADD CONSTRAINT barcodes_code_check CHECK (length(code) BETWEEN 1 AND 64);
