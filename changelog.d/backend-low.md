### Added

- **`DATABASE_MAX_CONNECTIONS`**: sets how many database connections Rollcall keeps open. The default stays 10, or 5 on SQLite.

### Changed

- **Backups use less memory**: a backup is written one table at a time instead of reading the whole database into memory first. The file is the same as before, and an encrypted backup still never writes the plain data to disk.
- **Faster lists on large databases**: the foreign keys that had no index now have one on SQLite and PostgreSQL. The Spoolman `GET /spool` list leaves out used-up and archived spools in the database query, and builds only the page asked for when sorted by number, which is what Spoolman clients ask for.

### Fixed

- **Searching on SQLite ignores case for every letter**: "écru" now finds a color named "ÉCRU". Before, SQLite matched case only for A to Z. The designer, license and printer filters in the model library also find names that start with a letter like "É".
- **Weight changes check access inside their transaction**: a spool unshared or unloaded from a printer while its weight was being changed is no longer changed.
