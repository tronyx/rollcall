-- What to print next: models in the order you want them, with how many of
-- each. Copies printed are counted from the prints of the model, so the
-- table keeps only what you said, plus any you counted by hand.
CREATE TABLE print_queue (
    id            BINARY(16) PRIMARY KEY,
    owner_id      BINARY(16) NOT NULL,
    model_id      BINARY(16) NOT NULL,
    plate         INT CHECK (plate IS NULL OR plate >= 1),
    copies        INT NOT NULL DEFAULT 1 CHECK (copies BETWEEN 1 AND 1000),
    printer_id    BINARY(16),
    position      INT NOT NULL DEFAULT 0,
    done_by_hand  INT NOT NULL DEFAULT 0 CHECK (done_by_hand BETWEEN 0 AND 1000),
    note          TEXT,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY print_queue_owner_idx (owner_id, position),
    KEY print_queue_model_idx (model_id),
    KEY print_queue_printer_idx (printer_id),
    CONSTRAINT print_queue_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT print_queue_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE CASCADE,
    CONSTRAINT print_queue_printer_fk FOREIGN KEY (printer_id) REFERENCES printers (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
