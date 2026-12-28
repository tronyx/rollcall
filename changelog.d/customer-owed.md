### Added

- **Shop**: the customers API says what each customer still owes, what they paid, how many orders are being worked on, and the day of their latest order: `owed`, `paid`, `open_orders` and `last_ordered_on`. An order paid too much doesn't lower what another order still owes. `spent` keeps its meaning: what their orders came to, paid or not.
