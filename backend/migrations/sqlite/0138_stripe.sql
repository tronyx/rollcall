-- Stripe: the restricted key an account makes payment links with. It's kept
-- like other saved secrets (encrypted with SECRET_KEY when it is set).
CREATE TABLE stripe_accounts (
    owner_id    BLOB PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    secret_key  TEXT,
    key_ending  TEXT NOT NULL,
    live        BOOLEAN NOT NULL,
    checked_at  TEXT,
    last_error  TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now'))
);
-- The links made for orders. A deleted order's stay until they're closed at
-- Stripe.
CREATE TABLE stripe_links (
    id          BLOB PRIMARY KEY,
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    order_id    BLOB REFERENCES orders (id) ON DELETE SET NULL,
    link_id     TEXT NOT NULL,
    session_id  TEXT,
    url         TEXT NOT NULL,
    amount      NUMERIC NOT NULL,
    currency    TEXT NOT NULL,
    asks        TEXT NOT NULL,
    live        BOOLEAN NOT NULL,
    state       TEXT NOT NULL,
    payment_id  BLOB,
    fee_known   BOOLEAN NOT NULL DEFAULT 0,
    refunded    NUMERIC,
    disputed    BOOLEAN NOT NULL DEFAULT 0,
    problem     TEXT,
    created_at  TEXT NOT NULL,
    paid_at     TEXT,
    checked_at  TEXT
);
CREATE INDEX stripe_links_order_idx ON stripe_links (order_id);
CREATE INDEX stripe_links_state_idx ON stripe_links (owner_id, state);
