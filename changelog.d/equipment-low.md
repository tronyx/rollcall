### Added

- **Printers**: give a nozzle, a plate or another spare a **Keep at least**. With fewer than that, its card shows **Running low** and "2 left, keep 3", and a notice above the list counts the items running low and can show only those. A card with a minimum has a **Used one** button that takes one off the quantity. The new **Nozzles, plates or other spares running low** notification tells you once when an item goes under its minimum. The API has `keep_at_least`, `running_low`, `POST /api/equipment/{id}/use` and the `equipment_low` event.
