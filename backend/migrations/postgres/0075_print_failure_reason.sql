-- Why a failed print failed (one of PrintFailureReason, NULL: not said), and
-- a short note. Cleared when the print is marked a success.
ALTER TABLE prints ADD COLUMN failure_reason VARCHAR(20);
ALTER TABLE prints ADD COLUMN failure_note TEXT;
