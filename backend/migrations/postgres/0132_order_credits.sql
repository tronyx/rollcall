-- Credits: some of an order taken back on a credit note, with its own
-- number in the shop's count of them (CN-1, CN-2), naming the invoice. A
-- credit is items (how many of each), the shipping, an amount, or tax
-- alone; charged, tax and money (what the customer gets) are positive.
-- The money is paid back with it as a refund, unless the seller says not
-- to. The order's total stays as invoiced: what it comes to now is the
-- total less what was credited.
CREATE TABLE order_credits (
    id            UUID PRIMARY KEY,
    owner_id      UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    order_id      UUID NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    number        INTEGER NOT NULL,
    credited_on   DATE NOT NULL,
    charged       NUMERIC(12,2) NOT NULL,
    tax           NUMERIC(12,2) NOT NULL,
    money         NUMERIC(12,2) NOT NULL,
    shipping      NUMERIC(12,2) NOT NULL DEFAULT 0,
    shipping_tax  NUMERIC(12,2) NOT NULL DEFAULT 0,
    tax_estimated BOOLEAN NOT NULL DEFAULT false,
    reason        VARCHAR(500),
    note          VARCHAR(500),
    refund_id     UUID REFERENCES order_payments (id) ON DELETE SET NULL,
    created_at    TIMESTAMPTZ NOT NULL
);
CREATE UNIQUE INDEX order_credits_number_idx ON order_credits (owner_id, number);
CREATE INDEX order_credits_order_idx ON order_credits (order_id);

-- How many of each item came back, and their share of the price and tax.
CREATE TABLE order_credit_items (
    credit_id UUID NOT NULL REFERENCES order_credits (id) ON DELETE CASCADE,
    item_id   UUID NOT NULL REFERENCES order_items (id) ON DELETE CASCADE,
    quantity  INTEGER NOT NULL,
    charged   NUMERIC(12,2) NOT NULL,
    tax       NUMERIC(12,2) NOT NULL,
    PRIMARY KEY (credit_id, item_id)
);
CREATE INDEX order_credit_items_item_idx ON order_credit_items (item_id);

-- The credit's tax by the order's rate's parts.
CREATE TABLE order_credit_taxes (
    id         UUID PRIMARY KEY,
    credit_id  UUID NOT NULL REFERENCES order_credits (id) ON DELETE CASCADE,
    name       VARCHAR(200) NOT NULL,
    rate       NUMERIC(9,6) NOT NULL,
    tax_amount NUMERIC(12,2) NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX order_credit_taxes_credit_idx ON order_credit_taxes (credit_id, sort_order);

ALTER TABLE order_numbers ADD COLUMN last_credit INTEGER DEFAULT 0;
