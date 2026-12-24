### Fixed

- **Printers**: the "items running low" notice above the equipment list counts only what the tab, printer and other filters would show, so **Show only these** shows that many. A link to the page without the low-only filter, such as **Printers** in the menu, now shows everything again instead of keeping it on.
- **Prints**: the **Mixed lots** badge on a folded print opens the print, which says which filament and lots, so it works on a touch screen. Screen readers read the lots with the badge.
- **Prints**: a sliced print waiting for its printer says which lots are mixed when you open it.
- **Locations**: a renamed Shelf is marked "(the Shelf)" in location pickers and filters, and tagged in **Settings › Locations**, so you can still tell which location can't be deleted.
- **Data kept**: the daily clean-up waits while a backup or restore is running, so it can't delete readings a restore is putting back.

### Changed

- **Data kept**: after the first clean-up, the daily thinning of humidity readings only reads the days with new readings, instead of every old reading each day. It keeps the same readings as before.
