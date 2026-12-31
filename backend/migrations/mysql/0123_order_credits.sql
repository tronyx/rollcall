-- Credits: some of an order taken back on a credit note, with its own
-- number in the shop's count of them (CN-1, CN-2), naming the invoice. A
-- credit is items (how many of each), the shipping, an amount, or tax
-- alone; charged, tax and money (what the customer gets) are positive.
-- The money is paid back with it as a refund, unless the seller says not
-- to. The order's total stays as invoiced: what it comes to now is the
-- total less what was credited.
CREATE TABLE order_credits (
    id            BINARY(16) PRIMARY KEY,
    owner_id      BINARY(16) NOT NULL,
    order_id      BINARY(16) NOT NULL,
    number        INT NOT NULL,
    credited_on   DATE NOT NULL,
    charged       DECIMAL(12,2) NOT NULL,
    tax           DECIMAL(12,2) NOT NULL,
    money         DECIMAL(12,2) NOT NULL,
    shipping      DECIMAL(12,2) NOT NULL DEFAULT 0,
    shipping_tax  DECIMAL(12,2) NOT NULL DEFAULT 0,
    tax_estimated BOOLEAN NOT NULL DEFAULT false,
    reason        VARCHAR(500),
    note          VARCHAR(500),
    refund_id     BINARY(16),
    created_at    DATETIME(6) NOT NULL,
    CONSTRAINT order_credits_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT order_credits_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE,
    CONSTRAINT order_credits_refund_fk FOREIGN KEY (refund_id) REFERENCES order_payments (id) ON DELETE SET NULL
);
CREATE UNIQUE INDEX order_credits_number_idx ON order_credits (owner_id, number);
CREATE INDEX order_credits_order_idx ON order_credits (order_id);

-- How many of each item came back, and their share of the price and tax.
CREATE TABLE order_credit_items (
    credit_id BINARY(16) NOT NULL,
    item_id   BINARY(16) NOT NULL,
    quantity  INT NOT NULL,
    charged   DECIMAL(12,2) NOT NULL,
    tax       DECIMAL(12,2) NOT NULL,
    PRIMARY KEY (credit_id, item_id),
    CONSTRAINT order_credit_items_credit_fk FOREIGN KEY (credit_id) REFERENCES order_credits (id) ON DELETE CASCADE,
    CONSTRAINT order_credit_items_item_fk FOREIGN KEY (item_id) REFERENCES order_items (id) ON DELETE CASCADE
);
CREATE INDEX order_credit_items_item_idx ON order_credit_items (item_id);

-- The credit's tax by the order's rate's parts.
CREATE TABLE order_credit_taxes (
    id         BINARY(16) PRIMARY KEY,
    credit_id  BINARY(16) NOT NULL,
    name       VARCHAR(200) NOT NULL,
    rate       DECIMAL(9,6) NOT NULL,
    tax_amount DECIMAL(12,2) NOT NULL,
    sort_order INT NOT NULL DEFAULT 0,
    CONSTRAINT order_credit_taxes_credit_fk FOREIGN KEY (credit_id) REFERENCES order_credits (id) ON DELETE CASCADE
);
CREATE INDEX order_credit_taxes_credit_idx ON order_credit_taxes (credit_id, sort_order);

ALTER TABLE order_numbers ADD COLUMN last_credit INT DEFAULT 0;
