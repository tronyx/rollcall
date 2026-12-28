### Added

- **Shop**: a customer's page lists others who may be the same person (the same email, phone number or name) under **May be the same person**. **Merge into** moves their orders, addresses and Etsy buyer id to this customer, fills in an email or phone this one lacks, adds their notes, and removes them, after saying what moves and that it can't be undone. **Not the same** stops offering them. The API has `POST /api/customers/{id}/merge` and `POST /api/customers/{id}/not-same`.

### Changed

- **Shop**: Etsy buyer ids are kept in their own table, so a customer merged from two Etsy buyers is found by either one's next order. Backups carry it, and an older backup comes back with each buyer's id moved there.
