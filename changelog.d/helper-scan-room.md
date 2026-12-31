### Fixed

- **Helpers**: a printer that a scan finds is now suggested in the helper's page even when something else on the network has filled the list of suggestions with made-up printers.
- **Helpers**: a suggestion found while the computer's clock was ahead no longer stays in the helper's page after the clock is put right.

### Security

- **Helpers**: the helper page's sign-in cookie has the `__Host-` prefix, so a browser takes it only over HTTPS and only for that host.
