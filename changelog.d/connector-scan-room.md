### Fixed

- **Rollcall Connectors**: a printer that a scan finds is now suggested in the Rollcall Connector's page even when something else on the network has filled the list of suggestions with made-up printers.
- **Rollcall Connectors**: a suggestion found while the computer's clock was ahead no longer stays in the Rollcall Connector's page after the clock is put right.

### Security

- **Rollcall Connectors**: the Rollcall Connector page's sign-in cookie has the `__Host-` prefix, so a browser takes it only over HTTPS and only for that host.
