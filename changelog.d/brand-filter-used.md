### Fixed

- **Brand filter**: the Spools page lists only the brands you have a spool of. A brand whose last spool you changed to another brand drops out (it stays while it's ticked, so you can clear it), and brands that only other accounts on the server use aren't listed. `GET /api/brands` takes `used=true` for this.
