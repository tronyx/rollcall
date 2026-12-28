### Added

- **Shop**: Refunds. **+ Add refund** on an order's **Payments** card records money given back, up to what was paid, and the order owes it again. Invoices list refunds after the payments.

### Changed

- **Shop**: Payments and refunds are voided, not deleted. A voided one stays on the card, struck through, with who voided it and when, and no longer counts toward the balance or the invoice. In the API, `DELETE /api/orders/{id}/payments/{payment_id}` is replaced by `POST /api/orders/{id}/payments/{payment_id}/void`, and a payment has `kind`, `voided_at` and `voided_by`.
