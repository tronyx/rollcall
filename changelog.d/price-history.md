### Added

- **Spool page**: a **Prices paid** section shows what you paid for the filament before, from your own spools of it, used up and archived ones too. Spools priced 0 and gifts are left out. A table lists each purchase's price per kg, what you paid and whether it was discounted, with the lowest marked. An entry of several spools counts as one purchase, even after you open its spools one by one. Each currency gets a small chart with its lowest, average (by weight) and latest price per kg. Currencies are never converted. The API has `GET /api/filaments/{id}/prices`.

### Changed

- **Spools**: a spool taken out of an entry of several, such as when you open one, keeps the day the entry was added, instead of the day it was taken out.
