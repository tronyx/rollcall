### Added

- **Shop › Invoices**: invoices have numbers of their own. An order gets the next one when it's first confirmed (or made past Quote) and keeps it, even if it's cancelled later, so your invoices have no gaps and no number is used twice. Quotes, and quotes that are cancelled, take none. The invoice, its PDF and the file name say "Invoice 7", with "Order #12" beside it, and an email's `{number}` gives the invoice's number. Orders already past Quote are numbered when you update, in the order of their order numbers. Cancelled ones are left out.
