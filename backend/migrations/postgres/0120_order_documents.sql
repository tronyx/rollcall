-- A copy of each invoice or quote PDF given out, emailed or downloaded, as
-- the browser made it: the file is in the uploads folder, under documents/,
-- named for its id. Kept with the order, and in backups.
CREATE TABLE order_documents (
    id         UUID PRIMARY KEY,
    order_id   UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    number     INTEGER NOT NULL,
    file_name  TEXT NOT NULL,
    size       BIGINT NOT NULL,
    sent_to    TEXT,
    actor_id   UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX order_documents_order_idx ON order_documents (order_id, created_at);
