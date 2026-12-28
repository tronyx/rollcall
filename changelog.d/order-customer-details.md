### Changed

- **Shop**: An order keeps its customer's name, email, phone and address as they were when it was confirmed. Editing or deleting the customer, or their address, no longer changes a confirmed order. A quote still follows the customer. Orders past Quote are given today's details when you update. In the API, each order has `customer_details`, and `POST /api/orders/{id}/customer-details` puts the customer's current details on it.
