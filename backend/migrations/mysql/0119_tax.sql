-- Tax worked out from saved rates. Each shop keeps its own rates, in one
-- to eight parts (a state, a city, a transit district), and an order that
-- uses one keeps a copy of it, so changing or archiving a saved rate never
-- changes an order. Every order so far keeps its tax as it was typed
-- (tax_mode 'manual'), collected by the seller, with its items taxable: no
-- money changes. The new columns on older tables stay nullable so a backup
-- from before them restores; the restore then fills them in the same way.
-- Allowed words are checked in Rust, as 0062 explains.

-- A shop's saved rates. The area (a country code, a region, postcode
-- prefixes separated by commas) suggests the rate for an address; a rate
-- with none, such as a craft fair's, is only picked by hand. The home rate
-- is for orders collected from the shop. checked_on is the day the seller
-- last confirmed it. A rate once used is archived, never deleted.
CREATE TABLE tax_rates (
    id              BINARY(16) PRIMARY KEY,
    owner_id        BINARY(16) NOT NULL,
    name            VARCHAR(200) NOT NULL,
    label           VARCHAR(200) NOT NULL,
    country         VARCHAR(2),
    region          VARCHAR(200),
    postal_prefixes TEXT,
    is_home         BOOLEAN NOT NULL DEFAULT false,
    prices_include  BOOLEAN NOT NULL DEFAULT false,
    shipping_taxed  BOOLEAN NOT NULL DEFAULT false,
    round_each      BOOLEAN NOT NULL DEFAULT false,
    checked_on      DATE,
    sort_order      INT NOT NULL DEFAULT 0,
    archived_at     DATETIME(6),
    created_at      DATETIME(6) NOT NULL,
    updated_at      DATETIME(6) NOT NULL,
    CONSTRAINT tax_rates_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX tax_rates_owner_idx ON tax_rates (owner_id, sort_order);

-- A saved rate's parts, each a percent with up to six decimals (9.975).
CREATE TABLE tax_rate_parts (
    id          BINARY(16) PRIMARY KEY,
    tax_rate_id BINARY(16) NOT NULL,
    name        VARCHAR(200) NOT NULL,
    rate        DECIMAL(9,6) NOT NULL,
    sort_order  INT NOT NULL DEFAULT 0,
    CONSTRAINT tax_rate_parts_rate_fk FOREIGN KEY (tax_rate_id) REFERENCES tax_rates (id) ON DELETE CASCADE
);
CREATE INDEX tax_rate_parts_rate_idx ON tax_rate_parts (tax_rate_id, sort_order);

-- On an order: the tax already inside its prices (tax stays the tax added
-- on top, so the total is items - discount + shipping + tax either way);
-- how its tax is set ('manual' typed, 'rate' worked out, 'untaxed' none,
-- with a reason); and who collects it ('seller', 'marketplace' such as
-- Etsy, or 'unknown').
ALTER TABLE orders ADD COLUMN tax_included DECIMAL(12,2) DEFAULT 0;
ALTER TABLE orders ADD COLUMN tax_mode VARCHAR(20) DEFAULT 'manual';
ALTER TABLE orders ADD COLUMN tax_collected_by VARCHAR(20) DEFAULT 'seller';

-- An item is taxed or not; its share of the discount and of the tax are
-- kept as worked out, so a later change to the sums can't alter an old
-- order. Left null in older backups, taxable reads as true.
ALTER TABLE order_items ADD COLUMN taxable BOOLEAN DEFAULT true;
ALTER TABLE order_items ADD COLUMN discount_share DECIMAL(12,2);
ALTER TABLE order_items ADD COLUMN tax_amount DECIMAL(12,2);

-- The copy of the rate an order uses, with the place it was matched on and
-- why there is no tax when there is none. rate_source is 'saved', 'typed'
-- or a provider's name; the saved rate's id goes when the rate is deleted.
CREATE TABLE order_tax (
    order_id            BINARY(16) PRIMARY KEY,
    tax_rate_id         BINARY(16),
    name                VARCHAR(200) NOT NULL,
    label               VARCHAR(200) NOT NULL,
    rate_source         VARCHAR(20) NOT NULL,
    rate_fetched_at     DATETIME(6),
    prices_include      BOOLEAN NOT NULL DEFAULT false,
    shipping_taxed      BOOLEAN NOT NULL DEFAULT false,
    round_each          BOOLEAN NOT NULL DEFAULT false,
    country             VARCHAR(2),
    region              VARCHAR(200),
    postal_code         VARCHAR(20),
    shipping_net        DECIMAL(12,2),
    shipping_tax        DECIMAL(12,2),
    untaxed_reason      VARCHAR(20),
    untaxed_note        TEXT,
    exempt_certificate  VARCHAR(200),
    customer_tax_id     VARCHAR(200),
    seller_tax_id       VARCHAR(200),
    changed_by_hand     BOOLEAN NOT NULL DEFAULT false,
    calculation_version INT NOT NULL DEFAULT 1,
    created_at          DATETIME(6) NOT NULL,
    updated_at          DATETIME(6) NOT NULL,
    CONSTRAINT order_tax_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE,
    CONSTRAINT order_tax_rate_fk FOREIGN KEY (tax_rate_id) REFERENCES tax_rates (id) ON DELETE SET NULL
);

-- The copied parts of an order's rate, with what each was worked out on.
CREATE TABLE order_taxes (
    id             BINARY(16) PRIMARY KEY,
    order_id       BINARY(16) NOT NULL,
    name           VARCHAR(200) NOT NULL,
    rate           DECIMAL(9,6) NOT NULL,
    taxable_amount DECIMAL(12,2) NOT NULL,
    tax_amount     DECIMAL(12,2) NOT NULL,
    sort_order     INT NOT NULL DEFAULT 0,
    CONSTRAINT order_taxes_order_fk FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE
);
CREATE INDEX order_taxes_order_idx ON order_taxes (order_id, sort_order);

-- The shop's tax: off by default (off is today's typed Tax box and nothing
-- else), the country it's registered in, and its tax ID with what it's
-- called there ("VAT number"). Left null in older backups, it reads as off.
ALTER TABLE user_settings ADD COLUMN tax_enabled BOOLEAN DEFAULT false;
ALTER TABLE user_settings ADD COLUMN tax_country VARCHAR(2);
ALTER TABLE user_settings ADD COLUMN tax_id_label VARCHAR(200);
ALTER TABLE user_settings ADD COLUMN tax_id VARCHAR(200);
