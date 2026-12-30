### Added

- **Shop › Orders**: **Import** adds orders from another shop's CSV or JSON file, or your own spreadsheet, with their customers and payments. You match its columns, and see a preview before anything is saved. Orders already imported from the same place are left out. An item with one of your products' SKUs gets that product's model, filament and plates. If any order has a problem, none is added (`POST /api/orders/import`).
