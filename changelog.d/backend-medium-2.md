### Fixed

- **Slice all**: plates still waiting for their prints are no longer dropped when something else is sliced (or one plate is sliced again) more than 15 minutes later. A new slice replaces only a waiting slice of the same name. A print takes the plate whose grams and time it matches, from any run of the slicer. A print the printer read from its own file never takes a slice that clearly isn't it, and a print started again from the printer doesn't take a slice it passed over last time. Slices under the slicer's temporary names that nothing takes go after a day.
