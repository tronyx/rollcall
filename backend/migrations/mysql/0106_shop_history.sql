-- The Shop's history: every change to an order and its payments, who made
-- it (an account, or Etsy when it came from there), when, and each field
-- before and after as JSON. Written with the change itself, never pruned,
-- and kept in backups. It outlives what it is about, so it points at the
-- order and the thing changed by id alone.
CREATE TABLE shop_history (
    id        BINARY(16) PRIMARY KEY,
    owner_id  BINARY(16) NOT NULL,
    actor_id  BINARY(16),
    via       VARCHAR(40),
    at        DATETIME(6) NOT NULL,
    entity    VARCHAR(20) NOT NULL,
    entity_id BINARY(16) NOT NULL,
    order_id  BINARY(16),
    action    VARCHAR(40) NOT NULL,
    changes   MEDIUMTEXT NOT NULL,
    CONSTRAINT shop_history_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT shop_history_actor_fk FOREIGN KEY (actor_id) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX shop_history_order_idx ON shop_history (owner_id, order_id, at);
