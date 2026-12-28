### Fixed

- **Printers**: a print you cancel on a Bambu Lab printer shows as Cancelled on its card, not Failed. Bambu Lab printers report a cancel as a failure with the cancel error; the API's `live.print_state` now says `CANCELLED` for it.
