-- The account a helper's slices are logged under: the ones the slicer script
-- hands the helper. Null, as every helper starts: it may send none.
ALTER TABLE helpers ADD COLUMN slices_owner_id BLOB REFERENCES users (id) ON DELETE SET NULL;
-- The slices taken from a helper lately, by the id the slicer script gave
-- each: one sent again after a lost answer is known, and logged once.
CREATE TABLE helper_slices (
    helper_id   BLOB NOT NULL REFERENCES helpers (id) ON DELETE CASCADE,
    slice_id    BLOB NOT NULL,
    received_at TEXT NOT NULL,
    PRIMARY KEY (helper_id, slice_id)
);
