-- A finished print you said isn't for an order: Rollcall stops suggesting
-- counting it toward one.
ALTER TABLE prints ADD COLUMN not_for_order BOOLEAN NOT NULL DEFAULT FALSE;
