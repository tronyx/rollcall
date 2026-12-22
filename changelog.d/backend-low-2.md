### Fixed

- **Only this spool keeps the filament's settings**: the spool's new filament keeps the reorder level and tuned settings of the one it had. Photos, barcodes, the product page and remembered slicer presets stay with the other spools' filament, and the dialog says so.
- **A product page shared by two finishes**: a new spool with the page joins the filament of its own finish, instead of either one, or failing with "already exists".
- **A failed plate of a Slice all takes its own slice**: a print that stopped part way or had objects skipped is matched by its whole plate's grams and time, as the printer's file has them, and the plates before it stay waiting. Before, it took the first plate's slice, and each plate after it took the next one's.
- **The print queue reads a sliced 3MF once**: what a 3MF added to a queued model takes to print is kept the first time the queue reads it, instead of on every visit until the model's page was opened.
- **Very long search words**: only the first 100 characters of a search word count, so a pasted wall of text no longer slows a SQLite search or fails it.
