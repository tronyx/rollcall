-- Orders: things you sell, for customers, with their items, what they
-- cost to print (from the prints linked to them) and where each order is
-- up to. Off until an account turns Orders on in Settings.

ALTER TABLE user_settings ADD COLUMN orders_enabled BOOLEAN NOT NULL DEFAULT false;

CREATE TABLE customers (
    id          BINARY(16) PRIMARY KEY,
    owner_id    BINARY(16) NOT NULL,
    name        VARCHAR(200) NOT NULL CHECK (length(trim(name)) > 0),
    email       VARCHAR(320),
    phone       VARCHAR(100),
    address     TEXT,
    notes       TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY customers_owner_idx (owner_id, name),
    CONSTRAINT customers_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE orders (
    id           BINARY(16) PRIMARY KEY,
    owner_id     BINARY(16) NOT NULL,
    -- 1, 2, 3 for each account, as the order is called.
    number       INT NOT NULL CHECK (number > 0),
    customer_id  BINARY(16),
    status       VARCHAR(20) NOT NULL DEFAULT 'quote' CHECK (status IN
            ('quote', 'confirmed', 'printing', 'ready', 'shipped', 'completed', 'cancelled')),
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
    UNIQUE KEY orders_number_uq (owner_id, number),
    KEY orders_customer_idx (customer_id),
    CONSTRAINT orders_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT orders_customer_fk FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE order_items (
    id           BINARY(16) PRIMARY KEY,
    order_id     BINARY(16) NOT NULL,
    sort_order     INT NOT NULL DEFAULT 0,
    description  VARCHAR(500) NOT NULL CHECK (length(trim(description)) > 0),
    model_id     BINARY(16),
    filament_id  BINARY(16),
    quantity     INT NOT NULL DEFAULT 1 CHECK (quantity > 0),
    unit_price   DECIMAL(12,2) NOT NULL DEFAULT 0 CHECK (unit_price >= 0),
    notes        TEXT,
    KEY order_items_order_idx (order_id, sort_order),
    CONSTRAINT order_items_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE,
    CONSTRAINT order_items_model_fk FOREIGN KEY (model_id) REFERENCES models (id) ON DELETE SET NULL,
    CONSTRAINT order_items_filament_fk FOREIGN KEY (filament_id) REFERENCES filaments (id) ON DELETE SET NULL
) DEFAULT CHARSET = utf8mb4;

-- The prints made for an item, and how many of it each one made.
CREATE TABLE order_item_prints (
    item_id   BINARY(16) NOT NULL,
    print_id  BINARY(16) NOT NULL,
    pieces    INT NOT NULL DEFAULT 1 CHECK (pieces > 0),
    PRIMARY KEY (item_id, print_id),
    KEY order_item_prints_print_idx (print_id),
    CONSTRAINT order_item_prints_item_fk FOREIGN KEY (item_id) REFERENCES order_items (id) ON DELETE CASCADE,
    CONSTRAINT order_item_prints_print_fk FOREIGN KEY (print_id) REFERENCES prints (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- Each change of an order's status, for its history.
CREATE TABLE order_events (
    id          BINARY(16) PRIMARY KEY,
    order_id    BINARY(16) NOT NULL,
    status      VARCHAR(20) NOT NULL,
    note        TEXT,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    KEY order_events_order_idx (order_id, created_at),
    CONSTRAINT order_events_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
