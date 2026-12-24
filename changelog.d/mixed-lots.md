### Added

- **Prints**: a warning when a print takes one filament from spools of different lots, whose color may differ. It shows while you pick the spools for a print or log one by hand, and the folded print shows **Mixed lots**. Spools with no lot number never count. Prints in the API have `mixed_lots` and `mixed_lot_filaments`, and a filament's `spool` has `filament_id` and `lot_number`.
