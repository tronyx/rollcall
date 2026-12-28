### Added

- **Shop**: a customer's page has a **History** card: what happened to their orders and payments, and merges into them, newest first, each change naming its order. It shows the latest ten, with **Show all** for the rest. The API has `GET /api/customers/{id}/history`, and history entries say which order they were about (`order_id`).
