### Fixed

- **Printers**: An OctoPrint print from the SD card, or one that is pausing, resuming, starting or being cancelled, and a Prusa print that is waiting on you now show as printing (or paused) on the printer cards, the live view and the wall, not as idle. In the API, a printer connection's `live` now has `busy` (a print is under way) and `paused` (it's under way but stopped).
