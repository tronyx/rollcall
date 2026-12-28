### Added

- **Shop**: Rollcall keeps a history of every change to an order and its payments: who made it (or that Etsy brought it in), when, and each field before and after. It is kept with the change itself, stays after the order is deleted, and goes into backups. For now it is in the API, at `GET /api/orders/{id}/history`; the order page shows it next.
