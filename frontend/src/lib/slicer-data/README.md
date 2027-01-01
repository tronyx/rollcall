# The slicers' filament presets

Rollcall fills in slicer profiles from these. They hold values of the filament presets that come with each slicer:

| File          | What                                       | From                                                                                         | License  |
| ------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------- | -------- |
| `bambu.json`  | The generic presets for Bambu Lab printers | [Bambu Studio 2.9.2](https://github.com/bambulab/BambuStudio/tree/v02.09.02.65), © Bambu Lab | AGPL-3.0 |
| `orca.json`   | The generic presets for Bambu Lab printers | [OrcaSlicer 2.5.5](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.5), © its contributors | AGPL-3.0 |
| `brands.json` | What the brands' own presets set           | Both                                                                                         | AGPL-3.0 |

They're under the GNU Affero General Public License, version 3, like the slicers they come from. The text is in [LICENSE.md](../../../../LICENSE.md).

The `links` in `brands.json`, which say what filament a preset is for, are from the [Open Filament Database](https://openfilamentdatabase.org/) 2026.12.30, © OpenFilamentCollective, under the [MIT license](https://github.com/OpenFilamentCollective/open-filament-database/blob/main/LICENSE).

Changed from the originals: each generic preset includes what it takes from its parents, lists with a value for each type of extruder are complete, and the names, ids and fields the slicers don't read as settings are left out. Of a brand's own preset, only the temperatures, max volumetric speed, flow ratio and fan speeds that the brand set are here, for Bambu Lab printers and for any printer. `fastest` is the highest max volumetric speed of any preset for a material on a printer.

Don't edit the files by hand. `scripts/slicer-presets.py` makes them from a checkout of each slicer's release and a copy of the Open Filament Database, and says how. Run it with the newest releases before a Rollcall release, update the versions above, and look over the changes: each line is one setting, preset or product.
