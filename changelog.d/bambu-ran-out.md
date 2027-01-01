### Added

- **Prints page**: a connected Bambu Lab printer now shows when a spool ran out partway. The print waits with the split filled in, as in **Ran out at 82%, about 40.61 g**. Rollcall offers it when the printer said the filament ran out, when you changed the spool in the slot during a pause or after it, or when the AMS moved on to another slot by itself in a print of one filament. **Check and split** lets you correct it first; **It didn't run out** goes back to taking the filament from one spool. Nothing is taken until you confirm.

### Fixed

- **Printers page**: on SQLite, picking the spool in a slot could fail with a server error when the printer reported something at the same moment.
