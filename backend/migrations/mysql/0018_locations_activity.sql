-- Locations can sit inside another (a dry box on a shelf in the garage)
-- and say how many spools fit. The activity feed records who changed what.

ALTER TABLE locations
    ADD COLUMN parent_id BINARY(16),
    ADD COLUMN capacity INT CHECK (capacity IS NULL OR capacity > 0);

CREATE TABLE activity (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    actor_id    BINARY(16),
    spool_id    BINARY(16),
    print_id    BINARY(16),
    action      VARCHAR(20) NOT NULL,
    subject     VARCHAR(500) NOT NULL,
    detail      TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY activity_owner_idx (owner_id, id),
    KEY activity_spool_idx (spool_id),
    CONSTRAINT activity_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT activity_actor_fk FOREIGN KEY (actor_id) REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT activity_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE SET NULL,
    CONSTRAINT activity_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
