### Added

- **Prints › Queue**: a queue entry can be for order items, and one entry can be for several orders of the same model, so one run serves them all. **For your orders** groups the items still to print by model. **Queue all … together** makes one entry for all of them, and **Queue** makes one for a single item. Each entry lists the orders it prints for, with links to them, and how many pieces of each.
- **Prints › Queue**: **Pieces a copy** on a queue entry, such as 14 clips on a plate. When you queue order items, the copies are worked out from it. A new entry takes it from the model's latest print with its pieces set, or 1. The API has `pieces_each` and `for_items` on queue entries.

### Changed

- **Prints › Queue**: **For your orders** no longer offers pieces that an entry for that order item already covers. An entry for no order still covers its model's pieces to go, oldest order first, as before.
