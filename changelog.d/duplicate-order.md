### Added

- **Shop › Orders**: **Duplicate** on an order makes a new quote from it, for a repeat order or a remake. The quote has the same customer, addresses, items (with their models, filaments, plates and notes), discount, shipping, delivery, notes and tax choice. Payments, prints, credit notes, dates, tracking and numbers stay with the original. A saved tax rate is used as it is now, and an address the customer no longer has is left out. The new order's history says which order it came from. The API has it as `POST /api/orders/{id}/duplicate`.
