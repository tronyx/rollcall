### Added

- **Prints**: pick one or more printers to see only the prints done on them, or **No printer** for the prints logged by hand or from a G-code file. The filter works with **Needs a spool** and the project list, and stays in the page's address. The API takes it as `printer_id` and `no_printer` on `GET /api/prints`.
