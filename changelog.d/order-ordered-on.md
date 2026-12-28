### Fixed

- **Shop**: Orders have the day they were **Ordered**, which the sales report and the invoice now go by. An Etsy order takes the day it was bought, so an order that came in weeks later, as the first read of a shop does, no longer counts in the wrong month or tax year. A new order is ordered today, and you can change the day. Earlier orders, and orders restored from an older backup, take the day they were made. The API has it as `ordered_on`.
