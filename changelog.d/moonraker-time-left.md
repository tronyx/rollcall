### Fixed

- **Klipper printers and the Snapmaker U1**: the time left on a print is now the slicer's own time for what's left of the file. Before, it was worked out from the time so far, which counts the heating and priming at the start: an 18-minute print could say 10 hours at 1%, and twice the real time halfway.
