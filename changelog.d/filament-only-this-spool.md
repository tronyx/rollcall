### Added

- **A filament for one spool**: editing a filament that other entries share asks whether the change is for **All N spools** or **Only this spool**. Only this spool gives it a filament of its own, such as the one roll that's matte, or moves it to one of yours that already matches; the others keep theirs. `PUT /api/spools/{id}/filament` is new.

### Changed

- **Filaments**: the finish is part of what makes a filament one, so a matte and a Standard spool of the same product are two filaments. Adding a spool, importing and the catalog match a filament with the same finish, where before a matte spool joined the Standard filament (as a Spoolman import with both did). A filament with no finish set now says **Standard** instead of **Not set**.
