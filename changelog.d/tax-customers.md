### Added

- **API**: a customer has `tax`: whether they're taxable, exempt (with a reason, the region it's for, a certificate number and the last day it counts) or reverse charge, and their tax ID. `POST /orders/totals` then suggests no tax for an exempt customer where and while the exemption counts, says when one has ended, and suggests no VAT for a reverse-charge customer. An order copies the customer's tax ID with their other details. Erasing a customer removes it too. The customer form comes in the next release step.
