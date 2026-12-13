-- What to print next: models in the order you want them, with how many of
-- each. Copies printed are counted from the prints of the model, so the
-- table keeps only what you said, plus any you counted by hand.
CREATE TABLE print_queue (
    id            UUID PRIMARY KEY DEFAULT uuidv7(),
    owner_id      UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    model_id      UUID NOT NULL REFERENCES models (id) ON DELETE CASCADE,
    plate         INTEGER CHECK (plate IS NULL OR plate >= 1),
    copies        INTEGER NOT NULL DEFAULT 1 CHECK (copies BETWEEN 1 AND 1000),
    printer_id    UUID REFERENCES printers (id) ON DELETE SET NULL,
    position      INTEGER NOT NULL DEFAULT 0,
    done_by_hand  INTEGER NOT NULL DEFAULT 0 CHECK (done_by_hand BETWEEN 0 AND 1000),
    note          TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX print_queue_owner_idx ON print_queue (owner_id, position);
