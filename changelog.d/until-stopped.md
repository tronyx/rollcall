### Fixed

- **Drying**: the Dry dialog has an **Until I stop it** box, for one spool or several, to dry with no time set even when the filament has a drying time. Before, the filament's time was used anyway. The API (`until_stopped`) and the AI assistants' `start_drying` can ask for this too.
