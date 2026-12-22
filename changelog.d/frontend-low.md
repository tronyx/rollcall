### Changed

- **Dark mode surfaces**: cards stand a little further off the page, and raised surfaces off cards. Grey text on a raised surface such as a field now reads at 4.7:1, above the 4.5:1 WCAG asks for. Menus and popovers have their own surface, a step above the card they open over.
- **Fields look the same everywhere**: the last seven fields with their own styling, in backup settings, the sort menu, the print weight, the "keep" count and the spool picker, now use the shared field style. The sort menu no longer disappears into the card in dark mode.
- **Light-mode icons**: the drag handle in Locations and the chevron on print cards are darker, at 3:1 or better against white.

### Fixed

- **Find it and slicer menus and the keyboard**: Escape closes them and puts the focus back on their button, instead of losing it. Screen readers no longer announce them as menus, since they are lists of links and buttons.
- **Add spool, opened again quickly**: closing the dialog cancels what it was loading, so an answer from an earlier opening can't fill in the location of the next.
