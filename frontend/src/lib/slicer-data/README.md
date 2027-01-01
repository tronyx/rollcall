# The slicers' generic filament presets

Rollcall fills in slicer profiles for Bambu Lab printers from these. They hold the values of the generic filament presets that come with each slicer:

| File         | From                                                                                         | License  |
| ------------ | -------------------------------------------------------------------------------------------- | -------- |
| `bambu.json` | [Bambu Studio 2.9.2](https://github.com/bambulab/BambuStudio/tree/v02.09.02.65), © Bambu Lab | AGPL-3.0 |
| `orca.json`  | [OrcaSlicer 2.5.5](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.5), © its contributors | AGPL-3.0 |

They're under the GNU Affero General Public License, version 3, like the slicers they come from. The text is in [LICENSE.md](../../../../LICENSE.md).

Changed from the originals: each preset includes what it takes from its parents, lists with a value for each type of extruder are complete, and the names, ids and fields the slicers don't read as settings are left out.

Don't edit the files by hand. `scripts/slicer-presets.py` makes them from a checkout of each slicer's release, and says how. Run it with the newest releases before a Rollcall release, update the versions above, and look over the changes: each line is one setting or one preset.
