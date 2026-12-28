### Added

- **Shop**: adding a customer says when someone already here has the same email, phone number (its digits) or name: **Already a customer?** names them, links to their page and, from an order, offers **Use** them instead. The API has `GET /api/customers/matches`.

### Fixed

- **Shop**: an Etsy buyer whose email belongs to a customer you added yourself becomes that customer, not a second one.
