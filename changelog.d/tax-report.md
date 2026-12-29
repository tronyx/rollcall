### Added

- **API › Orders**: `GET /api/orders/tax-report?from=…&to=…` adds up a period's sales and tax, one table per currency, with nothing converted. Sales count on the day they were ordered, and credit notes count on their own day. Quotes and cancelled orders are left out. It gives:
  - a summary: sales, shipping, marketplace sales, untaxed sales, taxed sales, tax collected, tax refunded and tax to pay;
  - taxed sales by place and rate;
  - untaxed sales by reason;
  - sales whose tax a marketplace collected;
  - orders to check before you file: typed tax, unknown collector, no reason, no address, or cancelled with money still on them;
  - one line per order and per credit note.

  It's a report from the rates and choices you entered, not a tax return.
