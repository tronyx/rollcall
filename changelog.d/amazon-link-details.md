### Fixed

- **Link parser**: when Amazon or another marketplace blocks the page, the brand and diameter are now read from the link itself. A title that names two brands ("SUNLU ... suitable for Bambu Lab") gives the first one, and a color such as "1000g Oak" becomes "Oak". Weights and diameters are also left out of the product name.
