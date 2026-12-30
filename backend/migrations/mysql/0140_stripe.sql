-- Stripe: the restricted key an account makes payment links with. It's kept
-- like other saved secrets (encrypted with SECRET_KEY when it is set).
CREATE TABLE stripe_accounts (
    owner_id    BINARY(16) PRIMARY KEY,
    secret_key  TEXT,
    key_ending  VARCHAR(10) NOT NULL,
    live        BOOLEAN NOT NULL,
    checked_at  DATETIME(6),
    last_error  TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT stripe_accounts_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
-- The links made for orders. A deleted order's stay until they're closed at
-- Stripe.
CREATE TABLE stripe_links (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    order_id    BINARY(16),
    link_id     VARCHAR(100) NOT NULL,
    session_id  VARCHAR(200),
    url         TEXT NOT NULL,
    amount      DECIMAL(12,2) NOT NULL,
    currency    VARCHAR(3) NOT NULL,
    asks        VARCHAR(10) NOT NULL,
    live        BOOLEAN NOT NULL,
    state       VARCHAR(20) NOT NULL,
    payment_id  BINARY(16),
    fee_known   BOOLEAN NOT NULL DEFAULT false,
    refunded    DECIMAL(12,2),
    disputed    BOOLEAN NOT NULL DEFAULT false,
    problem     TEXT,
    created_at  DATETIME(6) NOT NULL,
    paid_at     DATETIME(6),
    checked_at  DATETIME(6),
    KEY stripe_links_order_idx (order_id),
    KEY stripe_links_state_idx (owner_id, state),
    CONSTRAINT stripe_links_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT stripe_links_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
