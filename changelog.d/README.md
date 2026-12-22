# Unreleased changes

Each pull request adds a file here for its line in the [changelog](../CHANGELOG.md), instead of editing `CHANGELOG.md`. Separate files can't conflict, so pull requests merge in any order. Name the file after your branch, such as `brand-filter.md`.

A file has one `###` heading for each kind of change, with the entries under it as a list. The headings are `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed` and `Security`:

```markdown
### Fixed

- **Brand filter**: the Spools page lists only the brands you have a spool of.
```

Write each entry for someone using Rollcall: what changes for them, starting with the part of the app in bold.

A build of the app shows them as **Unreleased** in What's new. `python3 scripts/changelog.py` shows the entries combined, as the next release will list them, and `python3 scripts/changelog.py check` checks every file (CI runs it). A release runs `python3 scripts/changelog.py release X.Y.Z`, which moves them all into `CHANGELOG.md` under that version and deletes their files.
