### Added

- **Orders**: each order has a **Delivery** method: Ship, Pickup or Delivery, for one you drop off. A ready order shows the one button its method takes: **Mark Shipped**, **Ready for Pickup** or **Ready for Delivery**. The new **Pending delivery** status leads to **Mark Delivered**, and shows as late once its due date has passed. Carrier and tracking show only for orders that ship, and existing orders waiting for pickup, or with Pickup as their carrier, are set to Pickup. The API has `delivery_method` and the `delivery` status.

### Changed

- **Orders**: the buttons that move an order on use Title Case, such as **Confirm Order** and **Start Printing**.
