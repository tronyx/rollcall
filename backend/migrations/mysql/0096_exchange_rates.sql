-- Exchange rates, for the whole server: what 1 EUR buys in each currency.
-- Rollcall fetches the European Central Bank's rates once a day ('ecb'),
-- and an admin can type a rate ('manual'), which wins. A total in several
-- currencies is added up in the account's own currency through EUR.
-- Each statement stands alone, so a failure leaves nothing half done
-- (MySQL DDL isn't transactional).
CREATE TABLE exchange_rates (
    currency    CHAR(3) NOT NULL CHECK (currency REGEXP '^[A-Z]{3}$'),
    source      VARCHAR(10) NOT NULL CHECK (source IN ('ecb', 'manual')),
    rate        DECIMAL(20,10) NOT NULL CHECK (rate > 0),
    -- The day the rate is for: the bank's date, or the day it was typed.
    rate_date   DATE NOT NULL,
    updated_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (currency, source)
) DEFAULT CHARSET = utf8mb4;

-- Whether the daily fetch runs. On unless an admin turns it off.
ALTER TABLE app_settings ADD COLUMN exchange_rates_fetch BOOLEAN NOT NULL DEFAULT true;
