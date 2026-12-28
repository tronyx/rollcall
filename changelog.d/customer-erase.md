### Added

- **Shop**: **Erase** on a customer's **Their data** card, for a customer who asks to be forgotten. Their name, email, phone, notes, tags, addresses and Etsy id go, and so do the details their orders copied, the invoice and quote files kept for those orders, and who they were in the shop history. Their orders stay, as "Erased customer", so your totals don't change; a customer with no orders is deleted. It says first that backups made before still hold them, and that it can't be undone. The API has `POST /api/customers/{id}/erase`.
