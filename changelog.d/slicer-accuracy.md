### Added

- **Stats**: a **Slicer accuracy** card, which shows how far the slicer's grams are from what your scale sees, by filament and printer. It compares two weigh-ins of a spool with only prints between them. It leaves out pairs under 20 g and readings that can't be right, and says how many it skipped. The API has `GET /api/stats/slicer-accuracy`.
