### Fixed

- **Weight changes on PostgreSQL and MySQL**: a spool unshared or taken out of its printer while its weight is being changed now waits for that change, as on SQLite, instead of slipping in between the check and the save.
- **Brand filter on a large server**: the list of brands in use is worked out from the spools you can see, not from every account's filaments.
