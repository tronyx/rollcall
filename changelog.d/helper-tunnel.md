### Added

- **Helpers**: Rollcall now takes a helper's connection. A paired helper connects out to Rollcall with its key and keeps that connection open, and Settings › Apps and printers shows which helpers are connected right now, as it changes. Rollcall checks every 20 seconds that a helper is still there and takes one it hasn't heard from for a minute as gone. Removing a helper closes its connection at once, and restoring a backup closes them all: a helper the backup has connects again by itself. The helper program itself, and connecting printers through it, come later.
