### Added

- **API**: an order can work its tax out from a saved tax rate. Send `tax_details` with `mode` `rate` and a `rate_id` on `POST /api/orders` or `PUT /api/orders/{id}`. The order keeps its own copy of the rate, so changing the saved rate later changes no order. Orders also say `tax_included` (tax inside the prices), `tax_mode`, `before_tax` and each item's `taxable` and `tax_amount`. An order can instead have a rate typed just for it, or no tax with a reason (`mode` `untaxed`). `POST /api/orders/totals` previews what an order would come to, and which saved rate its address suggests, without saving it.

### Changed

- **API**: `tax` on `POST /api/orders` and `PUT /api/orders/{id}` may be left out. An order whose tax is worked out from a rate keeps it when a script saves the order back with the same `tax` or none; sending a different `tax` makes it the order's own typed amount. Scripts for shops whose prices include tax should read `tax_included`.
