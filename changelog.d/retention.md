### Added

- **Settings**: admins can pick how long Rollcall keeps the activity feed and humidity readings under **Settings › Data kept**: 3, 6, 12 or 24 months, 5 years, or everything (the default). Older activity is deleted, but each spool keeps its newest entry. Older humidity readings are thinned to the last one of each day for each spool and location. A clean-up runs once a day. The API has `/api/admin/retention`.
