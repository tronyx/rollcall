### Changed

- **Slicer script**: Rollcall's address and your token are now in a settings file next to the script, `rollcall-print.json`, which you download from the Prints page. The slicer's line then has neither. Lines with `--url` and `--token` keep working.

### Security

- **Slicer script**: if the script's line in your slicer has `--token`, the slicer saved that token in your G-code and project files (3MF), where anyone you shared one with can read it. Delete the token under **Settings › Your account**, make a new one and put it in `rollcall-print.json`. Files you already saved keep the old token, so deleting it is what makes them safe. The script also no longer sends the slicer's other settings to Rollcall, which never kept them.
