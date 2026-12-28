### Changed

- **Shop**: A customer with orders is archived, not deleted. Their orders keep them, and they are left out of the Customers list and the order page's **Customer** menu until **Unarchive**. **Show archived** lists them. A customer with no orders can still be deleted. Deleting an address that an order ships to archives it, so the order keeps it. In the API, `DELETE /api/customers/{id}` refuses a customer with orders; use `POST /api/customers/{id}/archive` and `/unarchive`.
