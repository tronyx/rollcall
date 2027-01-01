-- The account a helper's slices are logged under: the ones the slicer script
-- hands the helper. Null, as every helper starts: it may send none.
ALTER TABLE helpers ADD COLUMN slices_owner_id BINARY(16) NULL,
    ADD CONSTRAINT helpers_slices_owner_fk FOREIGN KEY (slices_owner_id) REFERENCES users (id) ON DELETE SET NULL;
-- The slices taken from a helper lately, by the id the slicer script gave
-- each: one sent again after a lost answer is known, and logged once.
CREATE TABLE helper_slices (
    helper_id   BINARY(16) NOT NULL,
    slice_id    BINARY(16) NOT NULL,
    received_at DATETIME(6) NOT NULL,
    PRIMARY KEY (helper_id, slice_id),
    CONSTRAINT helper_slices_helper_fk FOREIGN KEY (helper_id) REFERENCES helpers (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
