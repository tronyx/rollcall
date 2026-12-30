### Added

- **Shop › Orders**: tick orders that are ready to ship and press **Ship** to download them as a file for Pirate Ship, with each one's address, package size and weight. Upload it there to buy the labels (`GET /api/orders/pirate-ship.csv`, `PUT /api/orders/parcels`).
- **Settings › Shop**: **Package sizes** keeps the boxes and mailers you send orders in, in inches, and what each weighs empty (`/api/packages`).
- **Shop › Products**: a product can have a weight per piece, in ounces. With the package's weight, it fills in what an order weighs.
