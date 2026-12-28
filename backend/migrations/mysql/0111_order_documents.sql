-- A copy of each invoice or quote PDF given out, emailed or downloaded, as
-- the browser made it: the file is in the uploads folder, under documents/,
-- named for its id. Kept with the order, and in backups.
CREATE TABLE order_documents (
    id         BINARY(16) PRIMARY KEY,
    order_id   BINARY(16) NOT NULL,
    kind       VARCHAR(10) NOT NULL,
    number     INT NOT NULL,
    file_name  VARCHAR(100) NOT NULL,
    size       BIGINT NOT NULL,
    sent_to    VARCHAR(320),
    actor_id   BINARY(16),
    created_at DATETIME(6) NOT NULL,
    CONSTRAINT order_documents_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE,
    CONSTRAINT order_documents_actor_fk FOREIGN KEY (actor_id) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX order_documents_order_idx ON order_documents (order_id, created_at);
