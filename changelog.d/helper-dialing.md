### Added

- **Helpers**: a printer's connection can now go through a helper. The helper connects to the printer on its own network, and Rollcall follows the printer through it: Bambu Lab, Klipper, Prusa and OctoPrint printers alike. Rollcall asks a helper only for the printers on the helper's own list. A printer whose helper isn't connected waits, says so on its card, and is followed again as soon as the helper is back. Removing a helper turns its printers' connections off; none goes on to connect another way until you choose one. On your own server, admins can connect a printer through a helper, and members too while local network addresses are on for everyone. The helper program itself comes later.
- **Hosted Rollcall**: a hosted Rollcall follows the printers that connect through a helper, for admins and members, and tells you when one of them goes offline. A connection without a helper still waits there, and is still not saved.

### Changed

- **API**: saving a printer's connection (`PUT /api/printers/{id}/connection`) must now say how the printer is reached. Send `"helper_id": null` for Rollcall to connect to the printer itself, or a helper's id to go through that helper. A save without `helper_id` gets `400` with "Choose a helper, or none.", so a script written before there were helpers can't take a printer off its helper by accident. If you save connections from a script, add `"helper_id": null` to what it sends. Changing from one helper to another keeps its saved access code, password or API key. Moving a connection between a helper and a direct connection, either way, forgets the saved one, also at the same address: send `secret` with that save.
- **Accounts**: changing an account's role now starts that account's printer connections again, so what the account may connect to holds from that moment, not from the next restart. A view-only account's printers that connect through a helper stop being followed, and say so on their cards.

### Security

- **Printer connections**: a link that a printer hands Rollcall, such as the one to a print's file on a Prusa printer, must be at the printer's saved address. Rollcall no longer follows one that leads somewhere else, so a printer can't send its password or API key to another address.
- **Printer connections**: when a Klipper, Prusa or OctoPrint printer answers with a redirect, Rollcall follows it only on the same host, such as from `http` to `https` or to another port. A redirect to another host is not followed. If your printer's saved address redirects to another host, save the address it really is at.
