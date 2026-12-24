-- Exchange rates, for the whole server: what 1 EUR buys in each currency.
-- Rollcall fetches the European Central Bank's rates once a day ('ecb'),
-- and an admin can type a rate ('manual'), which wins. A total in several
-- currencies is added up in the account's own currency through EUR.
CREATE TABLE exchange_rates (
    currency    TEXT NOT NULL CHECK (length(currency) = 3 AND currency NOT GLOB '*[^A-Z]*'),
    source      TEXT NOT NULL CHECK (source IN ('ecb', 'manual')),
    rate        NUMERIC NOT NULL CHECK (rate > 0),
    -- The day the rate is for: the bank's date, or the day it was typed.
    rate_date   TEXT NOT NULL,
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (currency, source)
);

-- Whether the daily fetch runs. On unless an admin turns it off.
ALTER TABLE app_settings ADD COLUMN exchange_rates_fetch BOOLEAN NOT NULL DEFAULT 1;
