### Fixed

- **Slice all** in Bambu Studio and OrcaSlicer: every plate the slicer script sends now waits for its print. Before, each plate replaced the one before it, and only the last plate was recorded. Each print a printer reports takes the plate it matches by grams and print time, else the first plate still waiting. A plate only sliced to look at, and passed over for a later plate, is removed once the printer's own file shows which plate it printed.
