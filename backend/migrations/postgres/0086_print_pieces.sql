-- How many pieces a print made, as you set it: an order's share of the
-- print is its linked pieces out of these. Blank until you set it, and the
-- order is charged the whole print. `objects` is the count Rollcall found
-- (the print's 3MF, Klipper's objects, a library model's one plate), less
-- any objects skipped: only a suggestion for `pieces`. The objects skipped
-- mid-print and the grams that took off explain why its grams differ from
-- the sliced estimate; a printer that says when an object was skipped
-- (Bambu Lab) gives the percent the first one was skipped at, and its
-- grams are an estimate.
ALTER TABLE prints ADD COLUMN pieces INTEGER CHECK (pieces IS NULL OR pieces >= 1);
ALTER TABLE prints ADD COLUMN objects INTEGER CHECK (objects IS NULL OR objects >= 1);
ALTER TABLE prints ADD COLUMN objects_skipped INTEGER NOT NULL DEFAULT 0
    CHECK (objects_skipped >= 0);
ALTER TABLE prints ADD COLUMN skipped_grams NUMERIC(8,2)
    CHECK (skipped_grams IS NULL OR skipped_grams >= 0);
ALTER TABLE prints ADD COLUMN skipped_at INTEGER
    CHECK (skipped_at IS NULL OR (skipped_at >= 0 AND skipped_at <= 100));
