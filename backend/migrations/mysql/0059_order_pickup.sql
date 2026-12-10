-- "Pending pickup": printed and waiting for the customer to collect it.
-- The status CHECK has no name of ours (MySQL and MariaDB name a column's
-- CHECK differently), so orders is rebuilt. Foreign key checks are off
-- while it is, so its items and history keep pointing at it: dropping a
-- table doesn't touch the rows that refer to it then.
SET FOREIGN_KEY_CHECKS = 0;

CREATE TABLE orders_new (
    id           BINARY(16) PRIMARY KEY,
    owner_id     BINARY(16) NOT NULL,
    -- 1, 2, 3 for each account, as the order is called.
    number       INT NOT NULL CHECK (number > 0),
    customer_id  BINARY(16),
    status       VARCHAR(20) NOT NULL DEFAULT 'quote',
    -- Where it came from (Etsy, a market stall) and its number there.
    source       VARCHAR(200),
    external_ref VARCHAR(200),
    currency     CHAR(3) NOT NULL DEFAULT 'USD' CHECK (currency REGEXP '^[A-Z]{3}$'),
    discount     DECIMAL(12,2) NOT NULL DEFAULT 0 CHECK (discount >= 0),
    shipping     DECIMAL(12,2) NOT NULL DEFAULT 0 CHECK (shipping >= 0),
    tax          DECIMAL(12,2) NOT NULL DEFAULT 0 CHECK (tax >= 0),
    due_date     DATE,
    paid_at      DATETIME(6),
    shipped_at   DATETIME(6),
    carrier      VARCHAR(100),
    tracking     VARCHAR(200),
    notes        TEXT,
    created_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    address_id   BINARY(16),
    UNIQUE KEY orders_number_uq (owner_id, number),
    KEY orders_customer_idx (customer_id),
    KEY orders_address_idx (address_id),
    CONSTRAINT orders_status_ck CHECK (status IN
        ('quote', 'confirmed', 'printing', 'ready', 'pickup', 'shipped', 'completed', 'cancelled')),
    CONSTRAINT orders_owner_fk2 FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT orders_customer_fk2 FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE SET NULL,
    CONSTRAINT orders_address_fk2 FOREIGN KEY (address_id)
        REFERENCES customer_addresses (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;
INSERT INTO orders_new
    (id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
     shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
     updated_at, address_id)
SELECT id, owner_id, number, customer_id, status, source, external_ref, currency, discount,
       shipping, tax, due_date, paid_at, shipped_at, carrier, tracking, notes, created_at,
       updated_at, address_id
FROM orders;
DROP TABLE orders;
RENAME TABLE orders_new TO orders;

SET FOREIGN_KEY_CHECKS = 1;
