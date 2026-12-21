### Added

- **Merge from Select mode**: on the Spools page, select two or more sealed entries of the same filament, then **Merge…**. They go into the oldest one, as **Merge into this one** on a spool's page does, after a word saying what that does and what spools with no price count at.

### Fixed

- **Merging spools** with and without a price no longer spreads the known prices over every spool, which made each look cheaper: a spool with no price now counts at the priced ones' average per gram. Entries priced in different currencies can no longer be merged, where before their amounts were added as if in one currency.
