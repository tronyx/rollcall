### Added

- **Shop › Customers**: **Import** adds customers from another app's CSV or JSON file, or your own spreadsheet. You match its columns, and see who is already there before anything is saved. If any row has a problem, no one is added (`POST /api/customers/import`).

### Changed

- **Import spools**: a CSV file whose cells are parted by semicolons or tabs is read too, as some spreadsheets save them.
