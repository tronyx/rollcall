### Fixed

- **The installed app opens on its own files after an update**: installing a new version now keeps everything every page starts with, not only the first few files, so the first open after an update doesn't wait for them.
- **A full disk or a sign-in page can't break a page's files**: a file the app keeps for later is stored after the page has it, so a full disk no longer fails it. A page put in its place by something in front of Rollcall (a proxy's sign-in page) is never kept as that file.
- **Add spool ignores a late answer**: a product page or label that finishes reading after the dialog was closed, or after you moved on to typing it in, no longer fills in the form.
- **Keyboard focus after choosing a shop or slicer**: the focus goes back to the button instead of the top of the page.
- **Workshop mode**: a model's tag chips and the Download button in **Settings › Backups** are no longer underlined.
