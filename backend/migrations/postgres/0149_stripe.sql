-- Stripe: the restricted key an account makes payment links with. It's kept
-- like other saved secrets (encrypted with SECRET_KEY when it is set).
CREATE TABLE stripe_accounts (
    owner_id    UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    secret_key  TEXT,
    key_ending  VARCHAR(10) NOT NULL,
    live        BOOLEAN NOT NULL,
    checked_at  TIMESTAMPTZ,
    last_error  TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- The links made for orders. A deleted order's stay until they're closed at
-- Stripe.
CREATE TABLE stripe_links (
    id          UUID PRIMARY KEY,
    owner_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    order_id    UUID REFERENCES orders (id) ON DELETE SET NULL,
    link_id     VARCHAR(100) NOT NULL,
    session_id  VARCHAR(200),
    url         TEXT NOT NULL,
    amount      NUMERIC(12,2) NOT NULL,
    currency    VARCHAR(3) NOT NULL,
    asks        VARCHAR(10) NOT NULL,
    live        BOOLEAN NOT NULL,
    state       VARCHAR(20) NOT NULL,
    payment_id  UUID,
    fee_known   BOOLEAN NOT NULL DEFAULT false,
    refunded    NUMERIC(12,2),
    disputed    BOOLEAN NOT NULL DEFAULT false,
    problem     TEXT,
    created_at  TIMESTAMPTZ NOT NULL,
    paid_at     TIMESTAMPTZ,
    checked_at  TIMESTAMPTZ
);
CREATE INDEX stripe_links_order_idx ON stripe_links (order_id);
CREATE INDEX stripe_links_state_idx ON stripe_links (owner_id, state);
