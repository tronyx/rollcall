-- The Shop's history: every change to an order and its payments, who made
-- it (an account, or Etsy when it came from there), when, and each field
-- before and after as JSON. Written with the change itself, never pruned,
-- and kept in backups. It outlives what it is about, so it points at the
-- order and the thing changed by id alone.
CREATE TABLE shop_history (
    id        UUID PRIMARY KEY,
    owner_id  UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    actor_id  UUID REFERENCES users (id) ON DELETE SET NULL,
    via       TEXT,
    at        TIMESTAMPTZ NOT NULL,
    entity    TEXT NOT NULL,
    entity_id UUID NOT NULL,
    order_id  UUID,
    action    TEXT NOT NULL,
    changes   TEXT NOT NULL
);
CREATE INDEX shop_history_order_idx ON shop_history (owner_id, order_id, at);
