### Fixed

- **Installed app and Python leftovers**: a `__pycache__` folder left in `frontend/static` by running the slicer script from there is no longer downloaded by the installed app. The Docker image already left it out.
